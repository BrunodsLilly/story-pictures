//! Google's models, through the Gemini "interactions" API. [`GeminiPainter`]
//! draws with Nano Banana 3, and [`GeminiThinker`] runs the agent:
//! <https://ai.google.dev/gemini-api/docs/image-generation>, checked 2026-12-15.

mod prices;
mod reply;
#[cfg(any(test, feature = "testing"))]
pub mod stand_in;
#[cfg(test)]
mod tests;
mod thinker;
mod wire;

use std::{sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use domain::{ApiKey, Cost, ImageFormat, SizeLimit};
use ports::driven::{KeyStore, PaintRequest, Painter, Painting, PortError, PortResult};
use serde_json::json;

pub use thinker::GeminiThinker;
pub use wire::provider;
use wire::{NoReply, Wire};

const MODEL: &str = "gemini-nano-banana-3";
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
/// What a missing key is told.
const NO_KEY: &str =
    "there is no Gemini API key yet; on a Mac, store one with: story key set gemini";

pub struct GeminiPainter(Wire);

impl GeminiPainter {
    pub fn new(keys: Arc<dyn KeyStore>) -> Self {
        Self(Wire::new(keys))
    }

    /// Sends requests, and the key with them, somewhere other than Google.
    pub fn at(mut self, base_url: &str) -> Self {
        self.0.base_url = base_url.trim_end_matches('/').to_owned();
        self
    }

    pub fn waiting(mut self, timeout: Duration) -> Self {
        self.0.timeout = timeout;
        self
    }

    fn key(&self) -> PortResult<&ApiKey> {
        self.0.key()?.ok_or_else(|| failed(NO_KEY))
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
        let reply = self.0.post(key, body, "The picture");
        let reply = reply.map_err(|NoReply { why, .. }| failed(&why))?;
        reply::read(reply.status, &reply.text, request.sheets.len(), key).map_err(|e| failed(&e))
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

fn failed(why: &str) -> PortError {
    PortError::new("drawing with Gemini", why)
}
