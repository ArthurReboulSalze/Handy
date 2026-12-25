//! Dictation through a MoaWee session: the server gets the audio while the
//! person speaks, cuts it at their pauses, and has the text ready soon after
//! the last word, with a preview on the way.
//!
//! The server's side is in its `docs/spec-v2.md`, "Speech to text while
//! speaking". An older server has no sessions: see [`Opening::Unsupported`].

use std::time::Duration;

use futures_util::StreamExt;
use log::{debug, warn};
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use tauri::async_runtime::{block_on, spawn, JoinHandle};
use tokio::sync::mpsc;

use crate::pi_pipeline::{server_reason, CONNECT_TIMEOUT, REQUEST_TIMEOUT};

/// Audio sent in one request: 200 ms at 16 kHz.
const PIECE_SAMPLES: usize = 3_200;
/// How long the server has to take one piece of audio. It only stores it.
const PIECE_TIMEOUT: Duration = Duration::from_secs(10);
/// Times a piece is sent before the session is given up. The server skips
/// what it already has, so sending again is safe.
const PIECE_TRIES: usize = 3;
/// Times the preview is picked up again after the connection drops.
const PREVIEW_TRIES: usize = 3;

/// Shows the text heard so far: what is final, then what may still change.
pub type ShowPreview = Box<dyn Fn(&str, &str) + Send + Sync>;

/// What came of asking the server for a session.
pub enum Opening {
    Open(Session),
    /// The server is there, but too old or too busy for a session.
    Unsupported,
    Unreachable(String),
}

/// An open session. Dropping it without [`Session::finish`] leaves the server
/// to forget it; [`Session::abandon`] tells it to.
pub struct Session {
    client: Client,
    /// The session's own address on the server.
    url: String,
    pending: Vec<f32>,
    pieces: mpsc::UnboundedSender<Vec<u8>>,
    sender: JoinHandle<Result<(), String>>,
    preview: Option<JoinHandle<()>>,
}

fn sessions_url(base_url: &str) -> String {
    format!(
        "{}/moawee/v1/transcriptions",
        base_url.trim().trim_end_matches('/')
    )
}

/// Whether the server says it has sessions. `None` if it didn't answer.
pub async fn supported(client: &Client, base_url: &str) -> Option<bool> {
    let url = format!(
        "{}/moawee/v1/capabilities",
        base_url.trim().trim_end_matches('/')
    );
    // Twice, so that one lost connection doesn't hide the preview.
    for _ in 0..2 {
        match ask_capabilities(client, &url).await {
            Ok(found) => return Some(found),
            Err(e) => warn!("The server did not say what it can do: {}", e.without_url()),
        }
    }
    None
}

async fn ask_capabilities(client: &Client, url: &str) -> Result<bool, reqwest::Error> {
    let response = client.get(url).timeout(CONNECT_TIMEOUT).send().await?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(false);
    }
    let capabilities: Value = response.error_for_status()?.json().await?;
    Ok(capabilities["channels"]["stt"]["sessions"] == json!(true))
}

impl Session {
    /// Ask the server for a session. Blocks until it answers, so call it from
    /// a thread of its own. Without `show`, no preview is made: half the work
    /// for the server.
    pub fn open(
        client: Client,
        base_url: &str,
        language: &str,
        clean: bool,
        show: Option<ShowPreview>,
    ) -> Opening {
        let sessions = sessions_url(base_url);
        let request = client
            .post(&sessions)
            .timeout(PIECE_TIMEOUT)
            .json(&json!({"language": language, "clean": clean, "partials": show.is_some()}));
        let answer = block_on(async {
            let response = request.send().await?;
            let status = response.status();
            Ok::<_, reqwest::Error>((status, response.text().await?))
        });
        let (status, body) = match answer {
            Ok(answer) => answer,
            Err(e) => return Opening::Unreachable(e.without_url().to_string()),
        };
        let id = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|opened| opened["id"].as_str().map(str::to_string));
        let Some(id) = id.filter(|_| status.is_success()) else {
            debug!("The server opened no session ({status})");
            return Opening::Unsupported;
        };

        let url = format!("{sessions}/{id}");
        let (pieces, queue) = mpsc::unbounded_channel();
        Opening::Open(Self {
            sender: spawn(send_pieces(client.clone(), url.clone(), queue)),
            preview: show.map(|show| spawn(follow_preview(client.clone(), url.clone(), show))),
            client,
            url,
            pending: Vec::new(),
            pieces,
        })
    }

    /// Add 16 kHz mono audio.
    pub fn feed(&mut self, samples: &[f32]) {
        self.pending.extend_from_slice(samples);
        if self.pending.len() >= PIECE_SAMPLES {
            self.flush();
        }
    }

    /// Tell the server the person is still there though nothing is said: it
    /// closes a session that gets no audio for a minute.
    pub fn keep_alive(&mut self) {
        self.pending.extend_from_slice(&[0.0; PIECE_SAMPLES]);
        self.flush();
    }

    fn flush(&mut self) {
        if !self.pending.is_empty() {
            // A closed queue means a piece was lost: `finish` says why.
            let _ = self.pieces.send(pcm16(&self.pending));
            self.pending.clear();
        }
    }

    /// No more audio: wait for the whole text. An error means words may be
    /// missing, so the caller should send its own recording instead.
    pub fn finish(mut self) -> Result<String, String> {
        self.flush();
        let Self {
            client,
            url,
            pieces,
            sender,
            preview,
            ..
        } = self;
        // Closing the queue lets the sender end once everything is sent.
        drop(pieces);
        let text = block_on(async {
            sender.await.map_err(|e| e.to_string())??;
            let response = client
                .post(format!("{url}/close"))
                .timeout(REQUEST_TIMEOUT)
                .send()
                .await
                .map_err(|e| e.without_url().to_string())?;
            let status = response.status();
            let body = response
                .text()
                .await
                .map_err(|e| e.without_url().to_string())?;
            if !status.is_success() {
                return Err(server_reason(&body).unwrap_or_else(|| status.to_string()));
            }
            serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|closed| closed["text"].as_str().map(str::to_string))
                .ok_or_else(|| "the server gave no text".to_string())
        });
        if let Some(preview) = preview {
            preview.abort();
        }
        if text.is_err() {
            forget(client, url);
        }
        text
    }

    /// Drop the session and what the server holds of it.
    pub fn abandon(self) {
        self.sender.abort();
        if let Some(preview) = self.preview {
            preview.abort();
        }
        forget(self.client, self.url);
    }
}

fn forget(client: Client, url: String) {
    spawn(async move {
        let _ = client.delete(url).timeout(PIECE_TIMEOUT).send().await;
    });
}

/// 16-bit little-endian samples, as the server takes them.
fn pcm16(samples: &[f32]) -> Vec<u8> {
    samples
        .iter()
        .flat_map(|sample| ((sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes())
        .collect()
}

/// Send the audio in order, each piece with its place, until the queue closes.
async fn send_pieces(
    client: Client,
    url: String,
    mut queue: mpsc::UnboundedReceiver<Vec<u8>>,
) -> Result<(), String> {
    let mut sent = 0;
    while let Some(piece) = queue.recv().await {
        let size = piece.len();
        let address = format!("{url}/audio?at={sent}");
        let mut tries = 0;
        loop {
            tries += 1;
            let answer = client
                .post(&address)
                .header("Content-Type", "application/octet-stream")
                .timeout(PIECE_TIMEOUT)
                .body(piece.clone())
                .send()
                .await;
            match answer {
                Ok(response) if response.status().is_success() => break,
                Ok(response) => {
                    let status = response.status();
                    let body = response.text().await.unwrap_or_default();
                    return Err(server_reason(&body).unwrap_or_else(|| status.to_string()));
                }
                Err(e) if tries < PIECE_TRIES => {
                    warn!("Audio did not reach the server, sending it again: {}", {
                        e.without_url()
                    });
                }
                Err(e) => return Err(e.without_url().to_string()),
            }
        }
        sent += size;
    }
    Ok(())
}

/// The text of a session as its events tell it.
#[derive(Default)]
struct Preview {
    /// Final passages, put end to end.
    committed: String,
    /// The sentence being spoken, as heard so far.
    tentative: String,
    /// The last event read, to pick up from there.
    last_event: u64,
}

impl Preview {
    /// Read one line of the event stream. True when there is something new to
    /// show.
    fn read(&mut self, line: &str) -> bool {
        if let Some(id) = line.strip_prefix("id:") {
            self.last_event = id.trim().parse().unwrap_or(self.last_event);
            return false;
        }
        let Some(event) = line
            .strip_prefix("data:")
            .and_then(|data| serde_json::from_str::<Value>(data).ok())
        else {
            return false;
        };
        match event["type"].as_str() {
            Some("transcript.text.partial") => {
                self.tentative = event["text"].as_str().unwrap_or_default().to_string();
                true
            }
            Some("transcript.text.delta") => {
                self.committed
                    .push_str(event["delta"].as_str().unwrap_or_default());
                self.tentative.clear();
                true
            }
            _ => false,
        }
    }
}

/// Show what the server hears as it hears it. Only a preview: whatever goes
/// wrong here, the text comes from [`Session::finish`].
async fn follow_preview(client: Client, url: String, show: ShowPreview) {
    let mut preview = Preview::default();
    for _ in 0..PREVIEW_TRIES {
        let address = format!("{url}/events?after={}", preview.last_event);
        let Ok(response) = client.get(address).send().await else {
            continue;
        };
        if !response.status().is_success() {
            return;
        }
        let mut body = response.bytes_stream();
        // Whole lines only: a chunk can end anywhere, even inside a letter.
        let mut unread: Vec<u8> = Vec::new();
        let mut broken = false;
        while let Some(chunk) = body.next().await {
            let Ok(chunk) = chunk else {
                broken = true;
                break;
            };
            unread.extend_from_slice(&chunk);
            while let Some(end) = unread.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = unread.drain(..=end).collect();
                if preview.read(String::from_utf8_lossy(&line).trim_end()) {
                    show(preview.committed.trim(), preview.tentative.trim());
                }
            }
        }
        if !broken {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    #[test]
    fn a_preview_follows_the_events() {
        let mut preview = Preview::default();
        assert!(!preview.read("id: 1"));
        assert!(preview.read(r#"data: {"type": "transcript.text.partial", "text": "Bonjour à"}"#));
        assert_eq!(
            (preview.committed.as_str(), preview.tentative.as_str()),
            ("", "Bonjour à")
        );
        // A final passage takes the place of the preview.
        assert!(!preview.read("id: 4"));
        assert!(preview
            .read(r#"data: {"type": "transcript.text.delta", "delta": "Bonjour à tous.", "start": 0.0, "end": 1.0}"#));
        assert!(preview.read(r#"data: {"type": "transcript.text.delta", "delta": " Merci."}"#));
        assert_eq!(
            (preview.committed.as_str(), preview.tentative.as_str()),
            ("Bonjour à tous. Merci.", "")
        );
        assert_eq!(preview.last_event, 4);
        // The end, blank lines and events of a later server show nothing.
        assert!(!preview.read(r#"data: {"type": "transcript.text.done", "text": "x"}"#));
        assert!(!preview.read(""));
        assert!(!preview.read(r#"data: {"type": "something.new"}"#));
        assert!(!preview.read("data: not json"));
    }

    #[test]
    fn audio_is_sent_as_16_bit_little_endian() {
        assert_eq!(pcm16(&[0.0, 1.0, -2.0]), [0, 0, 0xff, 0x7f, 0x01, 0x80]);
    }

    #[test]
    fn a_server_that_is_off_is_unreachable() {
        let address = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .expect("a free local port");
        let opening = Session::open(
            Client::new(),
            &format!("http://{address}"),
            "fr",
            true,
            None,
        );
        assert!(matches!(opening, Opening::Unreachable(_)));
    }

    #[test]
    fn an_older_server_has_no_sessions() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free local port");
        let address = listener.local_addr().expect("its address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a request");
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            let body = r#"{"error": {"code": "not_found", "message": "no such route"}}"#;
            write!(
                stream,
                "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .expect("an answer");
        });
        let opening = Session::open(
            Client::new(),
            &format!("http://{address}"),
            "fr",
            true,
            None,
        );
        assert!(matches!(opening, Opening::Unsupported));
        server.join().expect("the server ends");
    }

    /// Against a real server, at the speed of speech:
    /// `MOAWEE_TEST_URL=http://… MOAWEE_TEST_WAV=….wav cargo test --lib
    /// a_real_session -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a MoaWee server and a recording"]
    fn a_real_session_hears_a_recording() {
        let url = std::env::var("MOAWEE_TEST_URL").expect("MOAWEE_TEST_URL");
        let wav = std::env::var("MOAWEE_TEST_WAV").expect("MOAWEE_TEST_WAV");
        let samples = crate::audio_toolkit::read_wav_samples(&wav).expect("a readable recording");
        assert_eq!(block_on(supported(&Client::new(), &url)), Some(true));

        let start = Instant::now();
        let shown = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&shown);
        let show: ShowPreview = Box::new(move |committed, tentative| {
            println!(
                "{:5.1}s  {committed} | {tentative}",
                start.elapsed().as_secs_f32()
            );
            seen.lock().unwrap().push(committed.to_string());
        });
        let Opening::Open(mut session) = Session::open(Client::new(), &url, "fr", true, Some(show))
        else {
            panic!("no session");
        };
        // By the clock: a sleep lasts longer than asked on Windows.
        let speech = Instant::now();
        for (spoken, frame) in (1..).zip(samples.chunks(480)) {
            session.feed(frame);
            let due = Duration::from_millis(30) * spoken;
            std::thread::sleep(due.saturating_sub(speech.elapsed()));
        }
        let end = Instant::now();
        let text = session.finish().expect("a text");
        println!(
            "text {:.2}s after the last word: {text}",
            end.elapsed().as_secs_f32()
        );
        assert!(!text.is_empty());
        assert!(!shown.lock().unwrap().is_empty(), "no preview");
        // What was shown as final is how the text starts.
        for committed in shown.lock().unwrap().iter() {
            assert!(text.trim().starts_with(committed.as_str()), "{committed}");
        }
    }
}
