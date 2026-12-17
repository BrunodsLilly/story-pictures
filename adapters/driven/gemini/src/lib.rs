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

use std::{sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use domain::{Cost, ImageFormat, SizeLimit};
use https::{Service, Wire};
use ports::driven::{KeyStore, PaintRequest, Painter, Painting, PortError, PortResult};
use serde_json::json;

pub use thinker::GeminiThinker;

pub static GOOGLE: Service = Service {
    id: "gemini",
    product: "Gemini",
    company: "Google",
    usage: "Google AI Studio",
    base_url: "https://generativelanguage.googleapis.com",
    key_header: ("x-goog-api-key", ""),
    // The version of the API that Google's examples ask for.
    headers: &[("api-revision", "2026-05-20")],
    // Google advises at least this for its slowest pictures.
    timeout: Duration::from_secs(300),
};
const PATH: &str = "/v1beta/interactions";

const MODEL: &str = "gemini-nano-banana-3";
/// The most one request may hold, prompt and sheets together:
/// <https://ai.google.dev/gemini-api/docs/image-understanding>
const LARGEST_REQUEST: usize = 20_000_000;
/// 4 characters and 10 things and places, checked 2026-12-15:
/// <https://ai.google.dev/gemini-api/docs/image-generation>
const MOST_SHEETS: usize = 14;
/// Our own choice, because Google names no size. Every sheet is read as 1,120
/// tokens however large it is (`prices::SHEET_TOKENS`), so more pixels than this
/// would add nothing. Fourteen sheets of this weight, the most a scene may have,
/// come to 18.7 MB once encoded, which still fits in `LARGEST_REQUEST`.
const LARGEST_SHEET: SizeLimit = SizeLimit {
    long_side: 1_536,
    bytes: 1_000_000,
};
const DRAWING: &str = "drawing with Gemini";

pub struct GeminiPainter(Wire);

impl GeminiPainter {
    pub fn new(keys: Arc<dyn KeyStore>) -> Self {
        Self(Wire::new(&GOOGLE, keys))
    }

    /// Sends requests, and the key with them, somewhere other than Google.
    pub fn at(self, base_url: &str) -> Self {
        Self(self.0.at(base_url))
    }

    pub fn waiting(self, timeout: Duration) -> Self {
        Self(self.0.waiting(timeout))
    }
}

impl Painter for GeminiPainter {
    fn model(&self) -> &str {
        MODEL
    }

    fn ready(&self) -> PortResult<()> {
        self.0.key(DRAWING).map(|_| ())
    }

    fn estimate(&self, sheets: usize) -> Cost {
        prices::estimate(sheets)
    }

    fn sheet_limit(&self) -> SizeLimit {
        LARGEST_SHEET
    }

    fn most_sheets(&self) -> usize {
        MOST_SHEETS
    }

    fn paint(&self, request: &PaintRequest) -> PortResult<Painting> {
        let key = self.0.key(DRAWING)?;
        let body = body(request)?;
        let reply = self.0.post(PATH, key, body, "The picture");
        let reply = reply.map_err(|none| failed(&none.why))?;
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
    PortError::new(DRAWING, why)
}
