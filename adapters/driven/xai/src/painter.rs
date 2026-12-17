//! Draws with Grok Imagine 2.0:
//! <https://docs.grok.com/developers/model-capabilities/images/multi-image-editing>,
//! checked 2026-12-16.

use std::{sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use domain::{ApiKey, Cost, Image, ImageFormat, SizeLimit};
use https::{Wire, detail};
use ports::driven::{KeyStore, PaintRequest, Painter, Painting, PortError, PortResult};
use serde_json::{Value as Json, json};

use crate::{XAI, charged, explain, message};

const DRAWING: &str = "drawing with Grok";
const MODEL: &str = "grok-imagine-image-2.0";
/// Named, because the default is xAI's to choose, and they bill the one it chose.
/// They advise `medium` for fine detail.
const QUALITY: &str = "medium";

/// Millionths of a dollar for one picture of this quality at 2K, and for each
/// attached one, checked 2026-12-16:
/// <https://docs.grok.com/developers/models/grok-imagine-image-2.0>
const PICTURE: u64 = 80_000;
const SHEET: u64 = 10_000;

const MOST_SHEETS: usize = 5;
/// For one attached picture, as xAI says for its models that read pictures:
/// <https://docs.grok.com/developers/models>. It names no limit for all together.
const LARGEST_FILE: usize = 25 * 1024 * 1024;
/// Our own choice, the same as for Gemini. xAI names no best size.
const LARGEST_SHEET: SizeLimit = SizeLimit {
    long_side: 1_536,
    bytes: 1_000_000,
};

pub struct GrokPainter(Wire);

impl GrokPainter {
    pub fn new(keys: Arc<dyn KeyStore>) -> Self {
        Self(Wire::new(&XAI, keys))
    }

    /// Sends requests, and the key with them, somewhere other than xAI.
    pub fn at(self, base_url: &str) -> Self {
        Self(self.0.at(base_url))
    }

    pub fn waiting(self, timeout: Duration) -> Self {
        Self(self.0.waiting(timeout))
    }
}

impl Painter for GrokPainter {
    fn model(&self) -> &str {
        MODEL
    }

    fn ready(&self) -> PortResult<()> {
        self.0.key(DRAWING).map(|_| ())
    }

    fn estimate(&self, sheets: usize) -> Cost {
        Cost::micros(PICTURE + SHEET * sheets as u64)
    }

    fn sheet_limit(&self) -> SizeLimit {
        LARGEST_SHEET
    }

    fn most_sheets(&self) -> usize {
        MOST_SHEETS
    }

    fn paint(&self, request: &PaintRequest) -> PortResult<Painting> {
        let key = self.0.key(DRAWING)?;
        let (path, body) = body(request)?;
        let reply = self.0.post(path, key, body.to_string(), "The picture");
        let reply = reply.map_err(|none| failed(&none.why))?;
        if reply.status != 200 {
            return Err(failed(&explain(reply.status, &reply.text, key).0));
        }
        let (image, cost) = read(&reply.text, key).map_err(|e| failed(&e))?;
        Ok(Painting {
            image,
            cost: cost.unwrap_or_else(|| self.estimate(request.sheets.len())),
        })
    }
}

/// Where to send it, and what. The sheets go in the order the prompt numbers them.
fn body(request: &PaintRequest) -> PortResult<(&'static str, Json)> {
    let count = request.sheets.len();
    if count > MOST_SHEETS {
        return Err(failed(&format!(
            "Grok takes at most {MOST_SHEETS} reference sheets for one picture, and this one \
             has {count}. Nothing was sent"
        )));
    }
    let mut sheets = Vec::new();
    for (i, sheet) in (1..).zip(&request.sheets) {
        let wrong = if sheet.format == ImageFormat::Svg {
            "is an SVG drawing, which Grok cannot read; use a PNG, JPEG or WebP"
        } else if sheet.bytes.len() > LARGEST_FILE {
            "is over 25 MB, the most that Grok takes; use a smaller file"
        } else {
            let data = STANDARD.encode(&sheet.bytes);
            sheets.push(json!({"url": format!("data:{};base64,{data}", sheet.format.mime())}));
            continue;
        };
        return Err(failed(&format!(
            "attached sheet {i} {wrong}. Nothing was sent"
        )));
    }
    let mut body = json!({
        "model": MODEL,
        "prompt": request.prompt,
        "n": 1,
        "aspect_ratio": "16:9",
        "resolution": "2k",
        "quality": QUALITY,
        "response_format": "b64_json",
    });
    Ok(match count {
        0 => ("/v1/images/generations", body),
        1 => {
            body["image"] = sheets.remove(0);
            ("/v1/images/edits", body)
        }
        _ => {
            body["images"] = sheets.into();
            ("/v1/images/edits", body)
        }
    })
}

/// The picture, and what it cost if the reply says so. Picks out only what is
/// needed, so that an odd detail elsewhere never loses a picture that was paid for.
fn read(body: &str, key: &ApiKey) -> Result<(Image, Option<Cost>), String> {
    let reply: Json = serde_json::from_str(body)
        .map_err(|_| "Grok's reply could not be read. It may have been charged")?;
    let Some(data) = reply["data"][0]["b64_json"].as_str() else {
        let said = detail(message(&reply["error"]), key);
        return Err(format!(
            "Grok replied without a picture{said}. It may have been charged"
        ));
    };
    let image = STANDARD.decode(data).ok().and_then(Image::from_bytes);
    let image =
        image.ok_or("Grok sent a picture that cannot be opened. It may have been charged")?;
    Ok((image, charged(&reply["usage"])))
}

fn failed(why: &str) -> PortError {
    PortError::new(DRAWING, why)
}
