//! xAI's models. [`GrokPainter`] draws with Grok Imagine 2.0, and [`GrokThinker`]
//! thinks with Grok 4.7: <https://docs.grok.com/developers/rest-api-reference>,
//! checked 2026-12-16.

mod painter;
#[cfg(any(test, feature = "testing"))]
pub mod stand_in;
#[cfg(test)]
mod tests;
mod thinker;

use std::time::Duration;

use domain::{ApiKey, Cost};
use https::{Service, detail};
use serde_json::Value as Json;

pub use painter::GrokPainter;
pub use thinker::GrokThinker;

pub static XAI: Service = Service {
    id: "xai",
    product: "Grok",
    company: "xAI",
    usage: "the xAI Console",
    // Not the one that stays in the United States, which costs a tenth more:
    // <https://docs.grok.com/developers/advanced-api-usage/regions>
    base_url: "https://api.x.ai",
    key_header: ("authorization", "Bearer "),
    headers: &[],
    timeout: Duration::from_secs(300),
};

/// What xAI says it charged, or None if it does not say. 10,000,000,000 ticks
/// are a dollar: <https://docs.grok.com/developers/cost-tracking>
fn charged(usage: &Json) -> Option<Cost> {
    const TICKS_IN_A_MICRO: u64 = 10_000;
    let ticks = usage["cost_in_usd_ticks"].as_u64().filter(|t| *t > 0)?;
    Some(Cost::micros(ticks.div_ceil(TICKS_IN_A_MICRO)))
}

/// What an HTTP error means, and whether it surely cost nothing:
/// <https://docs.grok.com/developers/debugging>
///
/// xAI charges for a request that breaks its usage rules, even if it makes nothing
/// of it, and does not say how it answers one:
/// <https://docs.grok.com/developers/pricing#usage-guidelines-violation-fee>
/// So only an error with another documented cause is free.
fn explain(status: u16, body: &str, key: &ApiKey) -> (String, bool) {
    let reply: Json = serde_json::from_str(body).unwrap_or_default();
    let message = message(&reply["error"]);
    // A wrong key comes as 400 or 401.
    let bad_key = status == 401 || status == 400 && message.to_lowercase().contains("api key");
    let (what, free) = match status {
        _ if bad_key => (
            "xAI rejected the API key; check it and store it again",
            true,
        ),
        300..400 | 404 | 405 | 415 | 422 => ("xAI did not accept the request", true),
        429 => (
            "too many requests to xAI for now; wait a little and try again",
            true,
        ),
        403 => (
            "xAI does not let this API key do this, or the request breaks its usage rules",
            false,
        ),
        500.. => (
            "xAI is having trouble or is too busy; try again later",
            false,
        ),
        _ => (
            "xAI did not accept the request, perhaps because it breaks its usage rules",
            false,
        ),
    };
    let end = if free {
        "Nothing was charged"
    } else {
        "It may have been charged"
    };
    let said = detail(message, key);
    (format!("{what} [HTTP {status}]{said}. {end}"), free)
}

/// The message of an error, which comes as text or as an object.
fn message(error: &Json) -> &str {
    let text = error.as_str().or_else(|| error["message"].as_str());
    text.unwrap_or_default()
}
