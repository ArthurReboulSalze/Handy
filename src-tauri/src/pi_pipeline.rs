//! HTTP client for the Orange Pi dictation pipeline.
//!
//! The pipeline server exposes `POST {base_url}/v1/pipeline`, taking a WAV
//! recording plus multipart form fields describing what the server should do
//! with it: the dictation language, whether to run its cleanup pass, and an
//! optional post-processing prompt and translation target. It answers with
//! JSON:
//!
//! ```json
//! { "text": "...", "result": "...", "timing": { } }
//! ```
//!
//! `text` is the raw transcription and is always present; `result` is the
//! post-processed text and is only sent when the server post-processed, so
//! the client falls back to `text` without it.
//!
//! This module is self-contained on purpose and is not wired into the app
//! yet, so nothing in `lib.rs` reaches it. `src-tauri/tests/pi_pipeline.rs`
//! mounts it for `cargo test pi_pipeline` until that happens.

use std::time::Duration;

use reqwest::multipart;

/// How long to wait for the pipeline server before giving up. The server
/// transcribes (and possibly post-processes) the whole recording, which needs
/// more headroom than a plain API call.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Suggested filename for the uploaded recording. Purely a hint for the
/// server; the bytes are sent raw.
const WAV_FILE_NAME: &str = "dictation.wav";

/// MIME type advertised for the uploaded recording.
const WAV_MIME_TYPE: &str = "audio/wav";

/// Body snippet kept in errors about an unusable server response, so a giant
/// HTML error page cannot flood a notice.
const MAX_ERROR_BODY_CHARS: usize = 300;

/// What the pipeline server should do with the recording.
#[derive(Debug, Clone)]
pub struct PipelineOptions {
    /// Language the dictation is in, as a code such as `fr`.
    pub language: String,
    /// Whether the server runs its cleanup pass on the transcript.
    pub clean: bool,
    /// Optional post-processing prompt. Empty means none.
    pub prompt: Option<String>,
    /// Optional language to translate the transcript into. Empty means none.
    pub translate_to: Option<String>,
}

/// The transcription returned by the pipeline server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineResult {
    /// Raw transcription, before post-processing.
    pub text: String,
    /// Post-processed text. Equals `text` when the server did not
    /// post-process.
    pub result: String,
}

/// One field of a pipeline request's multipart body.
///
/// A plain description instead of a `reqwest` part, so the request layout is
/// testable without network (`multipart::Form` cannot be inspected).
#[derive(Debug, Clone, PartialEq, Eq)]
enum FormField {
    /// A text field sent with its value.
    Text { name: &'static str, value: String },
    /// The file field carrying the raw WAV bytes.
    File { name: &'static str },
}

/// Drop empty optional strings so they are omitted from the request.
fn optional_field(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|value| !value.is_empty())
}

/// URL of the pipeline endpoint for a server base URL.
fn pipeline_url(base_url: &str) -> String {
    format!("{}/v1/pipeline", base_url.trim_end_matches('/'))
}

/// The multipart fields of a pipeline request, in the order they are appended
/// to the form.
fn form_fields(options: &PipelineOptions) -> Vec<FormField> {
    let mut fields = vec![
        FormField::File { name: "file" },
        FormField::Text {
            name: "language",
            value: options.language.clone(),
        },
        FormField::Text {
            name: "clean",
            value: options.clean.to_string(),
        },
    ];

    if let Some(prompt) = optional_field(&options.prompt) {
        fields.push(FormField::Text {
            name: "prompt",
            value: prompt.to_string(),
        });
    }
    if let Some(translate_to) = optional_field(&options.translate_to) {
        fields.push(FormField::Text {
            name: "translate_to",
            value: translate_to.to_string(),
        });
    }

    fields
}

/// The file part carrying the recording.
fn file_part(wav: &[u8]) -> Result<multipart::Part, String> {
    multipart::Part::bytes(wav.to_vec())
        .file_name(WAV_FILE_NAME)
        .mime_str(WAV_MIME_TYPE)
        .map_err(|e| format!("Failed to attach the recording to the pipeline request: {e}"))
}

/// Build the multipart body of a pipeline request.
fn build_multipart(wav: &[u8], options: &PipelineOptions) -> Result<multipart::Form, String> {
    let mut form = multipart::Form::new();
    for field in form_fields(options) {
        form = match field {
            FormField::Text { name, value } => form.text(name, value),
            // Exactly one file field exists (see `form_fields`), so the part
            // is built once, from the recording bytes.
            FormField::File { name } => form.part(name, file_part(wav)?),
        };
    }
    Ok(form)
}

/// Keep at most `MAX_ERROR_BODY_CHARS` characters of a response body for an
/// error message.
fn truncate_for_error(body: &str) -> String {
    if body.chars().count() <= MAX_ERROR_BODY_CHARS {
        return body.to_string();
    }
    let mut snippet: String = body.chars().take(MAX_ERROR_BODY_CHARS).collect();
    snippet.push('…');
    snippet
}

/// Parse a pipeline response, falling back to `text` when the server did not
/// post-process and so sent no `result`.
fn parse_pipeline_response(body: &str) -> Result<PipelineResult, String> {
    let value: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| format!("Pipeline response is not valid JSON: {e}"))?;

    let text = value
        .get("text")
        .and_then(|field| field.as_str())
        .ok_or_else(|| {
            format!(
                "Pipeline response has no text field: {}",
                truncate_for_error(body)
            )
        })?
        .to_string();

    let result = value
        .get("result")
        .and_then(|field| field.as_str())
        .unwrap_or(&text)
        .to_string();

    Ok(PipelineResult { text, result })
}

/// Transcribe a recording through the Orange Pi pipeline server.
///
/// `base_url` is the server root, with or without a trailing slash, e.g.
/// `http://orangepi.local:8000`. `wav` is the raw bytes of the recording
/// already encoded as WAV. The request carries a client-side timeout, since
/// the server may take a while to transcribe and post-process.
pub async fn post_pipeline(
    client: &reqwest::Client,
    base_url: &str,
    wav: &[u8],
    options: &PipelineOptions,
) -> Result<PipelineResult, String> {
    let form = build_multipart(wav, options)?;
    let response = client
        .post(pipeline_url(base_url))
        .timeout(REQUEST_TIMEOUT)
        .multipart(form)
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                format!(
                    "Pipeline request timed out after {}s",
                    REQUEST_TIMEOUT.as_secs()
                )
            } else {
                format!("Pipeline request failed: {e}")
            }
        })?;

    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|e| format!("Failed to read the pipeline response: {e}"))?;

    if !status.is_success() {
        return Err(format!(
            "Pipeline request failed with status {}: {}",
            status,
            truncate_for_error(&body)
        ));
    }

    parse_pipeline_response(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(prompt: Option<&str>, translate_to: Option<&str>) -> PipelineOptions {
        PipelineOptions {
            language: "fr".to_string(),
            clean: true,
            prompt: prompt.map(str::to_string),
            translate_to: translate_to.map(str::to_string),
        }
    }

    fn field_names(fields: &[FormField]) -> Vec<&'static str> {
        fields
            .iter()
            .map(|field| match field {
                FormField::Text { name, .. } | FormField::File { name } => *name,
            })
            .collect()
    }

    #[test]
    fn multipart_fields_carry_the_file_language_and_clean() {
        let fields = form_fields(&options(None, None));

        let mut names = field_names(&fields);
        names.sort_unstable();
        assert_eq!(names, vec!["clean", "file", "language"]);

        assert!(fields.contains(&FormField::Text {
            name: "language",
            value: "fr".to_string()
        }));
        assert!(fields.contains(&FormField::Text {
            name: "clean",
            value: "true".to_string()
        }));
    }

    #[test]
    fn clean_false_is_sent_as_false() {
        let mut no_cleanup = options(None, None);
        no_cleanup.clean = false;

        assert!(form_fields(&no_cleanup).contains(&FormField::Text {
            name: "clean",
            value: "false".to_string()
        }));
    }

    #[test]
    fn empty_prompt_and_translate_to_are_omitted() {
        for absent in [
            form_fields(&options(None, None)),
            form_fields(&options(Some(""), Some(""))),
        ] {
            let names = field_names(&absent);
            assert!(!names.contains(&"prompt"));
            assert!(!names.contains(&"translate_to"));
        }
    }

    #[test]
    fn prompt_and_translate_to_are_sent_when_set() {
        let fields = form_fields(&options(Some("tidy this up"), Some("en")));

        assert!(fields.contains(&FormField::Text {
            name: "prompt",
            value: "tidy this up".to_string()
        }));
        assert!(fields.contains(&FormField::Text {
            name: "translate_to",
            value: "en".to_string()
        }));
    }

    #[test]
    fn multipart_form_builds_with_the_recording_attached() {
        let form = build_multipart(b"RIFF...WAVE", &options(None, None));
        assert!(form.is_ok());
    }

    #[test]
    fn pipeline_url_tolerates_a_trailing_slash() {
        assert_eq!(
            pipeline_url("http://orangepi.local:8000"),
            "http://orangepi.local:8000/v1/pipeline"
        );
        assert_eq!(
            pipeline_url("http://orangepi.local:8000/"),
            "http://orangepi.local:8000/v1/pipeline"
        );
    }

    #[test]
    fn result_is_used_when_present() {
        let parsed = parse_pipeline_response(
            r#"{"text":"bonjour","result":"Bonjour !","timing":{"total_s":1.2}}"#,
        );
        assert_eq!(
            parsed,
            Ok(PipelineResult {
                text: "bonjour".to_string(),
                result: "Bonjour !".to_string()
            })
        );
    }

    #[test]
    fn missing_result_falls_back_to_text() {
        let parsed = parse_pipeline_response(r#"{"text":"bonjour","timing":{}}"#);
        assert_eq!(
            parsed,
            Ok(PipelineResult {
                text: "bonjour".to_string(),
                result: "bonjour".to_string()
            })
        );
    }

    #[test]
    fn null_result_falls_back_to_text() {
        let parsed = parse_pipeline_response(r#"{"text":"bonjour","result":null}"#);
        assert_eq!(
            parsed.map(|result| result.result),
            Ok("bonjour".to_string())
        );
    }

    #[test]
    fn unreadable_responses_are_errors() {
        assert!(parse_pipeline_response("not json").is_err());
        assert!(parse_pipeline_response(r#"{"result":"no text field"}"#).is_err());
    }
}
