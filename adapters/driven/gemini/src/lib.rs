//! Draws with Google's Nano Banana 3, through the Gemini "interactions" API:
//! <https://ai.google.dev/gemini-api/docs/image-generation>, checked 2026-12-15.

mod prices;
mod reply;
#[cfg(any(test, feature = "testing"))]
pub mod stand_in;
#[cfg(test)]
mod tests;

use std::{
    io::ErrorKind,
    sync::{Arc, OnceLock},
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use domain::{ApiKey, Cost, ImageFormat, Provider, SizeLimit};
use ports::driven::{KeyStore, PaintRequest, Painter, Painting, PortError, PortResult};
use serde_json::json;
use ureq::http::HeaderValue;

const MODEL: &str = "gemini-nano-banana-3";
const BASE_URL: &str = "https://generativelanguage.googleapis.com";
/// The version of the API that Google's examples ask for.
const API_REVISION: &str = "2026-05-20";
/// Google advises at least this for its slowest pictures.
const TIMEOUT: Duration = Duration::from_secs(300);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// The most one request may hold, prompt and sheets together:
/// <https://ai.google.dev/gemini-api/docs/image-understanding>
const LARGEST_REQUEST: usize = 20_000_000;
/// Our own choice, because Google names no size. Every sheet is read as 1,120
/// tokens however large it is (`prices::SHEET_TOKENS`), so more pixels than this
/// would add nothing. Fourteen sheets of this weight, the most a scene may have,
/// come to 18.7 MB once encoded, which still fits in `LARGEST_REQUEST`.
const LARGEST_SHEET: SizeLimit = SizeLimit {
    long_side: 1_536,
    bytes: 1_000_000,
};
/// Far above any 2K picture. It only stops a runaway reply.
const LARGEST_REPLY: u64 = 100_000_000;

/// Whose key these adapters use.
pub fn provider() -> Provider {
    Provider::parse("gemini").expect("a valid short name")
}

pub struct GeminiPainter {
    keys: Arc<dyn KeyStore>,
    /// Read once, because the Keychain may ask the user each time.
    key: OnceLock<ApiKey>,
    base_url: String,
    timeout: Duration,
}

impl GeminiPainter {
    pub fn new(keys: Arc<dyn KeyStore>) -> Self {
        Self {
            keys,
            key: OnceLock::new(),
            base_url: BASE_URL.to_owned(),
            timeout: TIMEOUT,
        }
    }

    /// Sends requests, and the key with them, somewhere other than Google.
    pub fn at(mut self, base_url: &str) -> Self {
        self.base_url = base_url.trim_end_matches('/').to_owned();
        self
    }

    pub fn waiting(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn key(&self) -> PortResult<&ApiKey> {
        if let Some(key) = self.key.get() {
            return Ok(key);
        }
        let key = self.keys.load(&provider())?.ok_or_else(|| {
            failed("there is no Gemini API key yet; on a Mac, store one with: story key set gemini")
        })?;
        Ok(self.key.get_or_init(|| key))
    }
}

impl Painter for GeminiPainter {
    fn model(&self) -> &str {
        MODEL
    }

    fn ready(&self) -> PortResult<()> {
        self.key().map(|_| ())
    }

    fn estimate(&self, sheets: usize) -> Cost {
        prices::estimate(sheets)
    }

    fn sheet_limit(&self) -> SizeLimit {
        LARGEST_SHEET
    }

    fn paint(&self, request: &PaintRequest) -> PortResult<Painting> {
        let key = self.key()?;
        let body = body(request)?;
        let mut secret = HeaderValue::from_str(key.reveal()).map_err(|e| failed(&e.to_string()))?;
        secret.set_sensitive(true);
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(self.timeout))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .http_status_as_error(false)
            // The key goes to one address only.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build()
            .into();
        let mut response = agent
            .post(format!("{}/v1beta/interactions", self.base_url))
            .header("x-goog-api-key", secret)
            .header("api-revision", API_REVISION)
            .header("content-type", "application/json")
            .send(body)
            .map_err(|e| failed(&unanswered(&e)))?;
        let text = response
            .body_mut()
            .with_config()
            .limit(LARGEST_REPLY)
            .read_to_string()
            .map_err(|e| failed(&unanswered(&e)))?;
        let status = response.status().as_u16();
        reply::read(status, &text, request.sheets.len(), key).map_err(|e| failed(&e))
    }
}

/// The prompt, then the sheets in the order it numbers them.
fn body(request: &PaintRequest) -> PortResult<String> {
    let mut input = vec![json!({"type": "text", "text": request.prompt})];
    for (i, sheet) in (1..).zip(&request.sheets) {
        if sheet.format == ImageFormat::Svg {
            return Err(failed(&format!(
                "attached sheet {i} is an SVG drawing, which Gemini cannot read; \
                 use a PNG, JPEG or WebP. Nothing was sent"
            )));
        }
        input.push(json!({
            "type": "image",
            "mime_type": sheet.format.mime(),
            "data": STANDARD.encode(&sheet.bytes),
        }));
    }
    let body = json!({
        "model": MODEL,
        "input": input,
        "response_format": {
            "type": "image",
            "mime_type": "image/jpeg",
            "aspect_ratio": "16:9",
            "image_size": "2K",
        },
        // Otherwise Google keeps the prompt and pictures for 55 days.
        "store": false,
    })
    .to_string();
    if body.len() > LARGEST_REQUEST {
        return Err(failed(&format!(
            "the sheets are too big together: {} MB to send, and Gemini takes {}. \
             Use smaller files. Nothing was sent",
            body.len().div_ceil(1_000_000),
            LARGEST_REQUEST / 1_000_000
        )));
    }
    Ok(body)
}

/// Only a failure to connect is sure to be free. After that Google may have
/// drawn the picture, and charged for it, without the reply getting here.
fn unanswered(error: &ureq::Error) -> String {
    use ureq::{Error, Timeout};
    let never_sent = match error {
        Error::HostNotFound | Error::ConnectionFailed => true,
        Error::Timeout(Timeout::Resolve | Timeout::Connect) => true,
        Error::Io(e) => matches!(
            e.kind(),
            ErrorKind::ConnectionRefused
                | ErrorKind::HostUnreachable
                | ErrorKind::NetworkUnreachable
                | ErrorKind::NetworkDown
        ),
        _ => false,
    };
    if never_sent {
        format!("cannot reach Google; check the internet connection ({error}). Nothing was charged")
    } else if matches!(error, Error::Timeout(_)) {
        "Gemini took too long to answer. The picture may have been charged, \
         so look at your usage in Google AI Studio before trying again"
            .to_owned()
    } else {
        format!(
            "the connection to Google broke ({error}). The picture may have been charged, \
             so look at your usage in Google AI Studio before trying again"
        )
    }
}

fn failed(why: &str) -> PortError {
    PortError::new("drawing with Gemini", why)
}
