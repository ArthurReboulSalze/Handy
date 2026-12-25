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
//! This module is wired into the app: `managers/transcription.rs` calls
//! `post_pipeline` when `remote_transcription_enabled` is on, in place of the
//! local engine.

use std::time::Duration;

use reqwest::multipart;

/// How long to wait for the pipeline server before giving up. The server
/// transcribes (and possibly post-processes) the whole recording, each stage
/// with its own 60 s budget, so the client waits for the sum plus headroom.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(180);

/// How long to wait for the server to pick up. It lives on the home network:
/// one that hasn't answered by then is off, and the user should hear it now.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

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

/// The HTTP client for the pipeline server.
pub fn client() -> Result<reqwest::Client, PipelineError> {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
        .map_err(|e| PipelineError::Other(format!("Failed to build the pipeline client: {e}")))
}

/// Why a pipeline request failed. Running out of memory is told apart so Handy
/// can explain it in the user's language instead of quoting the server.
#[derive(Debug, PartialEq)]
pub enum PipelineError {
    /// MoaWee refused to load a model; holds its own message, for the log.
    OutOfMemory(String),
    Other(String),
}

impl std::fmt::Display for PipelineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OutOfMemory(message) | Self::Other(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for PipelineError {}

/// Whether an error answer, `{"error": {"code": ...}}`, says the server has no
/// room left for the model.
pub fn is_out_of_memory(body: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(body)
        .is_ok_and(|value| value["error"]["code"].as_str() == Some("insufficient_memory"))
}

/// The message of an error answer, `{"error": {"message": ...}}`.
pub fn server_reason(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let message = value.get("error")?.get("message")?.as_str()?;
    Some(truncate_for_error(message))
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
) -> Result<PipelineResult, PipelineError> {
    let form = build_multipart(wav, options).map_err(PipelineError::Other)?;
    let response = client
        .post(pipeline_url(base_url))
        .timeout(REQUEST_TIMEOUT)
        .multipart(form)
        .send()
        .await
        .map_err(|e| {
            // A server that is off times out too, but on connecting.
            PipelineError::Other(if e.is_connect() {
                format!("The server at {} can't be reached", base_url.trim())
            } else if e.is_timeout() {
                format!(
                    "Pipeline request timed out after {}s",
                    REQUEST_TIMEOUT.as_secs()
                )
            } else {
                format!("Pipeline request failed: {e}")
            })
        })?;

    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|e| PipelineError::Other(format!("Failed to read the pipeline response: {e}")))?;

    if !status.is_success() {
        // The server's own reason reads better than its JSON.
        let message = server_reason(&body).unwrap_or_else(|| {
            format!(
                "Pipeline request failed with status {}: {}",
                status,
                truncate_for_error(&body)
            )
        });
        return Err(if is_out_of_memory(&body) {
            PipelineError::OutOfMemory(message)
        } else {
            PipelineError::Other(message)
        });
    }

    parse_pipeline_response(&body).map_err(PipelineError::Other)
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

    #[tokio::test]
    async fn a_server_that_is_off_is_named() {
        // Bound then freed: nothing listens on that port.
        let address = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .expect("a free local port");
        let options = PipelineOptions {
            language: "fr".to_string(),
            clean: false,
            prompt: None,
            translate_to: None,
        };
        let base_url = format!("http://{address}");
        let client = client().expect("the client builds");
        let error = post_pipeline(&client, &base_url, b"RIFF", &options).await;
        assert_eq!(
            error,
            Err(PipelineError::Other(format!(
                "The server at {base_url} can't be reached"
            )))
        );
    }

    #[test]
    fn a_full_server_is_told_apart() {
        assert!(is_out_of_memory(
            r#"{"error": {"message": "plein", "code": "insufficient_memory"}}"#
        ));
        assert!(!is_out_of_memory(
            r#"{"error": {"message": "lent", "code": "model_loading"}}"#
        ));
        assert!(!is_out_of_memory("<html>Bad Gateway</html>"));
    }

    #[test]
    fn a_server_error_keeps_its_message() {
        assert_eq!(
            server_reason(
                r#"{"error": {"message": "pas assez de mémoire", "code": "insufficient_memory"}}"#
            ),
            Some("pas assez de mémoire".to_string())
        );
        assert_eq!(server_reason("<html>Bad Gateway</html>"), None);
        assert_eq!(server_reason(r#"{"error": "texte seul"}"#), None);
    }

    #[test]
    fn unreadable_responses_are_errors() {
        assert!(parse_pipeline_response("not json").is_err());
        assert!(parse_pipeline_response(r#"{"result":"no text field"}"#).is_err());
    }
}
