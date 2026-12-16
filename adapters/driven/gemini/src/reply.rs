//! Turns Google's reply into a picture or one clear line about what went wrong.
//! Codes: <https://ai.google.dev/gemini-api/docs/api-errors>, checked 2026-12-15.
//! Google does not bill a request that ends in an HTTP error:
//! <https://ai.google.dev/gemini-api/docs/billing#am-i-charged-for-failed-requests>

use base64::{Engine, engine::general_purpose::STANDARD};
use domain::{ApiKey, Image};
use ports::driven::Painting;
use serde::Deserialize;
use serde_json::Value;

use crate::prices::{self, Usage};

/// The prompt, or the picture drawn from it, was refused.
const REFUSED: &[&str] = &[
    "safety",
    "recitation",
    "language",
    "prohibited_content",
    "spii",
    "blocklist",
    "jailbreak",
    "image_safety",
    "image_prohibited_content",
    "image_recitation",
    "image_other",
    "content_blocked",
];

const REFUSED_SCENE: &str = "Gemini's safety or content filters refused this scene; \
     change its words and try again";

const REJECTED: &str = "Google rejected the API key; check it and store it again \
     (a new key can take a minute to work)";

#[derive(Default)]
pub struct Fault {
    pub code: String,
    pub message: String,
}

impl Fault {
    /// Google's older services put a number in `code` and the name in `status`.
    pub fn read(error: &Value) -> Self {
        let text = |field: &str| error[field].as_str().unwrap_or_default();
        let code = match text("code") {
            "" => text("status").to_lowercase(),
            code => code.to_owned(),
        };
        Self {
            code,
            message: text("message").to_owned(),
        }
    }
}

/// Picks out only what is needed, so that an odd detail elsewhere in the reply
/// never loses a picture that was paid for.
pub fn read(status: u16, body: &str, sheets: usize, key: &ApiKey) -> Result<Painting, String> {
    let reply: Option<Value> = serde_json::from_str(body).ok();
    if status != 200 {
        let fault = reply.map(|r| Fault::read(&r["error"])).unwrap_or_default();
        let why = explain(status, &fault, key, REFUSED_SCENE);
        return Err(format!("{why}. Nothing was charged"));
    }
    let reply = reply.ok_or("Gemini's reply could not be read. It may have been charged")?;
    let output: Vec<&Value> = items(&reply["steps"])
        .filter(|step| step["type"] == "model_output")
        .flat_map(|step| items(&step["content"]))
        .collect();
    // The last one is the finished picture.
    let pictures = output.iter().filter(|c| c["type"] == "image");
    let Some(data) = pictures.filter_map(|c| c["data"].as_str()).next_back() else {
        let why = match items(&reply["errors"]).next() {
            Some(error) => explain(status, &Fault::read(error), key, REFUSED_SCENE),
            None => {
                let said: Vec<_> = output.iter().filter_map(|c| c["text"].as_str()).collect();
                let said = detail(&said.join(" "), key);
                format!("Gemini replied without a picture{said}")
            }
        };
        return Err(format!("{why}. It may have been charged"));
    };
    let image = STANDARD.decode(data).ok().and_then(Image::from_bytes);
    let usage = Usage::deserialize(&reply["usage"]).unwrap_or_default();
    Ok(Painting {
        image: image
            .ok_or("Gemini sent a picture that cannot be opened. It may have been charged")?,
        cost: prices::charged(&usage, sheets),
    })
}

pub fn items(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}

impl Fault {
    pub fn is_refusal(&self) -> bool {
        REFUSED.contains(&self.code.as_str())
    }
}

/// `refused` is what to say if the filters stopped it.
pub fn explain(status: u16, fault: &Fault, key: &ApiKey, refused: &'static str) -> String {
    let code = fault.code.as_str();
    let what = match (status, code) {
        _ if fault.is_refusal() => refused,
        (_, "no_image") => "Gemini could not make a picture of this scene",
        (401, _) => REJECTED,
        (400, _) if fault.message.contains("API key not valid") => REJECTED,
        (402, _) => "the Gemini account has no credit left; add some in Google AI Studio",
        (403, _) => {
            "Google does not let this API key do this; check the key, its project and billing"
        }
        (429, "quota_exceeded") => {
            "the Gemini quota for today is used up; wait for it to reset or ask Google for more"
        }
        (429, _) => "too many requests to Gemini for now; wait a little and try again",
        (400, "failed_precondition") => {
            "Google is not ready to work for this account; check that billing is on"
        }
        (500.., _) => "Gemini is having trouble or is too busy; try again later",
        _ => "Gemini did not accept the request",
    };
    let label = match code {
        "" => format!(" [HTTP {status}]"),
        code => format!(" [{code}]"),
    };
    format!("{what}{label}{}", detail(&fault.message, key))
}

/// The other side's own words: one short line, without the key if it was echoed.
pub fn detail(message: &str, key: &ApiKey) -> String {
    const LONGEST: usize = 200;
    let hidden = message.replace(key.reveal(), "[key]");
    let line = hidden.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut short: String = line.chars().take(LONGEST).collect();
    if short.len() < line.len() {
        short.push('…');
    }
    let short = short.trim_end_matches('.');
    if short.is_empty() {
        String::new()
    } else {
        format!(": {short}")
    }
}
