//! Google's prices for `gemini-nano-banana-3`, standard tier, checked 2026-12-15:
//! <https://ai.google.dev/gemini-api/docs/pricing#gemini-nano-banana-3>
//! Those for the thinking model are in `thinker`.

use domain::Cost;
use serde::Deserialize;

/// Millionths of a dollar for a million tokens, so $1.50 is 1,500,000.
const INPUT: u64 = 1_500_000;
const TEXT_AND_THINKING: u64 = 7_500_000;
const IMAGE: u64 = 30_000_000;

/// One 2K picture, whatever its shape. $0.0504 at the price above.
const PICTURE_TOKENS: u64 = 1_680;

/// One attached picture at the default `resolution`, checked 2026-12-15:
/// <https://ai.google.dev/gemini-api/docs/media-resolution>
const SHEET_TOKENS: u64 = 1_120;

/// The parts of the reply's `usage` that are charged for.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Usage {
    total_input_tokens: Option<u64>,
    total_output_tokens: u64,
    output_tokens_by_modality: Vec<ModalityTokens>,
    /// Counted apart from the output.
    total_thought_tokens: u64,
}

#[derive(Deserialize)]
struct ModalityTokens {
    modality: String,
    tokens: u64,
}

/// The picture and its sheets. The prompt and the model's thinking add a little
/// that Google does not say beforehand.
pub fn estimate(sheets: usize) -> Cost {
    price(sheets as u64 * SHEET_TOKENS, 0, PICTURE_TOKENS)
}

/// What the reply says was used, at list price. Anything the reply leaves out
/// is counted as in [`estimate`].
pub fn charged(usage: &Usage, sheets: usize) -> Cost {
    let input = usage
        .total_input_tokens
        .unwrap_or(sheets as u64 * SHEET_TOKENS);
    let pictures: u64 = usage
        .output_tokens_by_modality
        .iter()
        .filter(|m| m.modality == "image")
        .map(|m| m.tokens)
        .sum();
    let pictures = if pictures == 0 {
        PICTURE_TOKENS
    } else {
        pictures
    };
    let text = usage.total_output_tokens.saturating_sub(pictures);
    price(input, text + usage.total_thought_tokens, pictures)
}

fn price(input: u64, text: u64, image: u64) -> Cost {
    let total = input * INPUT + text * TEXT_AND_THINKING + image * IMAGE;
    Cost::micros(total.div_ceil(1_000_000))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(json: &str) -> Usage {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn the_estimate_is_the_list_price_plus_the_sheets() {
        assert_eq!(estimate(0), Cost::micros(50_400));
        assert_eq!(estimate(2), Cost::micros(50_400 + 2 * 1_680));
    }

    #[test]
    fn every_kind_of_token_has_its_own_price() {
        let usage = usage(
            r#"{"total_input_tokens": 1000, "total_output_tokens": 1780,
                "output_tokens_by_modality": [
                    {"modality": "text", "tokens": 100}, {"modality": "image", "tokens": 1680}],
                "total_thought_tokens": 300, "total_tokens": 3080}"#,
        );
        assert_eq!(charged(&usage, 1), Cost::micros(1_500 + 3_000 + 50_400));
    }

    #[test]
    fn gaps_in_the_usage_fall_back_to_the_list_price() {
        assert_eq!(charged(&usage("{}"), 2), estimate(2));
        let no_breakdown = usage(r#"{"total_input_tokens": 1000, "total_output_tokens": 1680}"#);
        assert_eq!(charged(&no_breakdown, 1), Cost::micros(1_500 + 50_400));
    }
}
