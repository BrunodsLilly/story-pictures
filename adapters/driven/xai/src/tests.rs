mod thinking;

use std::{sync::Arc, time::Duration};

use domain::{ApiKey, Cost, Image, ImageFormat};
use fakes::MemoryKeys;
use https::stand_in::nobody;
use ports::driven::{KeyStore, PaintRequest, Painter};
use serde_json::{Value as Json, json};

use crate::{
    GrokPainter, XAI,
    stand_in::{Answer, StandIn, picture_reply},
};

const KEY: &str = "test-key-123";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0 finished";

fn keys() -> Arc<MemoryKeys> {
    let keys = MemoryKeys::default();
    keys.save(&XAI.provider(), &ApiKey::parse(KEY).unwrap())
        .unwrap();
    Arc::new(keys)
}

fn painter(url: &str) -> GrokPainter {
    GrokPainter::new(keys()).at(url)
}

fn drawing() -> StandIn {
    StandIn::start(Answer::Reply(200, picture_reply(JPEG)))
}

fn sheet(start: &[u8], name: &str) -> Image {
    Image::from_bytes([start, name.as_bytes()].concat()).unwrap()
}

fn request(sheets: Vec<Image>) -> PaintRequest {
    PaintRequest {
        prompt: "a fox".into(),
        sheets,
    }
}

/// The message, after checking what must hold for every failure.
fn failure(answer: Answer) -> String {
    let server = StandIn::start(answer);
    let painter = painter(server.url()).waiting(Duration::from_millis(500));
    let error = painter.paint(&request(vec![sheet(PNG, "fox")]));
    let message = error.unwrap_err().to_string();
    assert_eq!(server.received().len(), 1, "tried again: {message}");
    assert!(
        !message.contains(KEY) && !message.contains('\n'),
        "{message}"
    );
    message
}

#[test]
fn sends_the_prompt_and_the_sheets_in_order() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let server = drawing();
    let painter = painter(server.url());
    let sheets = vec![sheet(PNG, "fox"), sheet(JPEG, "owl"), sheet(PNG, "bat")];
    let painting = painter.paint(&request(sheets.clone())).unwrap();
    assert_eq!(painting.image.format, ImageFormat::Jpeg);
    assert_eq!(painting.image.bytes, JPEG);
    assert_eq!(painting.cost, Cost::micros(100_000));
    painter.paint(&request(sheets[..1].to_vec())).unwrap();
    painter.paint(&request(Vec::new())).unwrap();

    let received = server.received();
    let head = received[0].head.to_lowercase();
    assert!(head.starts_with("post /v1/images/edits http/1.1\r\n"));
    assert!(head.contains(&format!("authorization: bearer {KEY}\r\n")));
    let image = |mime: &str, image: &Image| json!({"url": format!("data:{mime};base64,{}", STANDARD.encode(&image.bytes))});
    let with = |more: Json| {
        let mut body = json!({
            "model": "grok-imagine-image-2.0",
            "prompt": "a fox",
            "n": 1,
            "aspect_ratio": "16:9",
            "resolution": "2k",
            "quality": "medium",
            "response_format": "b64_json",
        });
        for (name, value) in more.as_object().unwrap() {
            body[name] = value.clone();
        }
        body
    };
    let fox = image("image/png", &sheets[0]);
    let all = json!([
        fox,
        image("image/jpeg", &sheets[1]),
        image("image/png", &sheets[2])
    ]);
    assert_eq!(received[0].body, with(json!({"images": all})));
    // One goes in a field of its own, and none to another address.
    assert!(received[1].head.starts_with("POST /v1/images/edits "));
    assert_eq!(received[1].body, with(json!({"image": fox})));
    assert!(received[2].head.starts_with("POST /v1/images/generations "));
    assert_eq!(received[2].body, with(json!({})));
}

#[test]
fn the_estimate_is_the_list_price_with_every_sheet() {
    let painter = painter(&nobody());
    assert_eq!(painter.estimate(0), Cost::micros(80_000));
    assert_eq!(painter.estimate(3), Cost::micros(110_000));
}

#[test]
fn a_reply_without_a_cost_counts_as_estimated() {
    for usage in [
        json!(null),
        json!({}),
        json!({"cost_in_usd_ticks": null}),
        json!({"cost_in_usd_ticks": 0}),
    ] {
        let mut reply: Json = serde_json::from_str(&picture_reply(JPEG)).unwrap();
        reply["usage"] = usage;
        let server = StandIn::start(Answer::Reply(200, reply.to_string()));
        let painter = painter(server.url());
        let painting = painter.paint(&request(vec![sheet(PNG, "fox"); 2])).unwrap();
        assert_eq!(painting.cost, painter.estimate(2));
    }
    // A part of a millionth of a dollar is a whole one.
    let usage = json!({"cost_in_usd_ticks": 10_001});
    assert_eq!(crate::charged(&usage), Some(Cost::micros(2)));
}

#[test]
fn without_a_key_nothing_is_sent() {
    let server = drawing();
    let painter = GrokPainter::new(Arc::new(MemoryKeys::default())).at(server.url());
    for error in [
        painter.ready().unwrap_err(),
        painter.paint(&request(Vec::new())).unwrap_err(),
    ] {
        let error = error.to_string();
        assert!(error.contains("story key set xai"), "{error}");
    }
    assert!(server.received().is_empty());
}

#[test]
fn what_grok_cannot_take_is_caught_before_sending() {
    let server = drawing();
    let painter = painter(server.url());
    let refused = |sheets| painter.paint(&request(sheets)).unwrap_err().to_string();
    for (message, expected) in [
        (
            refused(vec![sheet(PNG, "fox"); 6]),
            "at most 5 reference sheets for one picture, and this one has 6",
        ),
        (
            refused(vec![sheet(PNG, "fox"), sheet(b"<svg", "/>")]),
            "sheet 2 is an SVG",
        ),
        (
            refused(vec![sheet(PNG, &"x".repeat(26 * 1024 * 1024))]),
            "sheet 1 is over 25 MB",
        ),
    ] {
        assert!(message.contains(expected), "{message}");
        assert!(message.ends_with("Nothing was sent"), "{message}");
    }
    assert!(server.received().is_empty());
    painter.paint(&request(vec![sheet(PNG, "fox"); 5])).unwrap();
}

#[test]
fn only_an_error_that_cannot_be_the_usage_rules_is_free() {
    let text = |message: &str| json!({"code": "x", "error": message}).to_string();
    let object = json!({"error": {"code": "x", "message": format!("Some\nkey {KEY}.")}});
    for (status, body, expected, free) in [
        (401, object.to_string(), "rejected the API key", true),
        (
            400,
            text("Incorrect API key provided."),
            "rejected the API key",
            true,
        ),
        (404, text("No such model"), "did not accept", true),
        (422, text("n: wrong"), "did not accept", true),
        (429, text("slow"), "too many requests", true),
        (307, String::new(), "[HTTP 307]", true),
        (
            400,
            text("Content rejected"),
            "breaks its usage rules",
            false,
        ),
        (
            403,
            text("Content rejected"),
            "breaks its usage rules",
            false,
        ),
        (500, text("oh"), "too busy", false),
        (502, "<html>\n</html>".into(), "too busy", false),
    ] {
        let message = failure(Answer::Reply(status, body));
        assert!(message.contains(expected), "{message}");
        let end = if free {
            "Nothing was charged"
        } else {
            "It may have been charged"
        };
        assert!(message.ends_with(end), "{message}");
    }
    let message = failure(Answer::Reply(401, object.to_string()));
    assert!(
        message.contains("[HTTP 401]: Some key [key]. "),
        "{message}"
    );
}

#[test]
fn a_reply_without_a_usable_picture_may_have_been_charged() {
    let data = |data: Json| json!({ "data": data }).to_string();
    for (answer, expected) in [
        (Answer::Reply(200, "not json".into()), "could not be read"),
        (Answer::Reply(200, data(json!([]))), "without a picture"),
        (
            Answer::Reply(200, json!({"error": {"message": "Blocked"}}).to_string()),
            "without a picture: Blocked",
        ),
        (
            Answer::Reply(200, data(json!([{"b64_json": "AAAA"}]))),
            "cannot be opened",
        ),
        (Answer::HangUp, "connection to xAI broke"),
        (Answer::Half(picture_reply(JPEG)), "connection to xAI broke"),
        (Answer::Silence, "took too long"),
    ] {
        let message = failure(answer);
        assert!(message.contains(expected), "{message}");
        assert!(message.contains("may have been charged"), "{message}");
    }
    let error = painter(&nobody()).paint(&request(Vec::new())).unwrap_err();
    let error = error.to_string();
    assert!(error.contains("cannot reach xAI"), "{error}");
    assert!(error.ends_with("Nothing was charged"), "{error}");
}
