mod thinking;

use std::{net::TcpListener, sync::Arc, time::Duration};

use domain::{ApiKey, Cost, Image, ImageFormat};
use fakes::MemoryKeys;
use ports::driven::{KeyStore, PaintRequest, Painter};
use serde_json::json;

use crate::{
    GeminiPainter, provider,
    stand_in::{Answer, StandIn},
};

const KEY: &str = "test-key-123";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0 finished";

fn painter(url: &str) -> GeminiPainter {
    let keys = MemoryKeys::default();
    keys.save(&provider(), &ApiKey::parse(KEY).unwrap())
        .unwrap();
    GeminiPainter::new(Arc::new(keys)).at(url)
}

fn sheet(start: &[u8], name: &str) -> Image {
    Image::from_bytes([start, name.as_bytes()].concat()).unwrap()
}

fn request() -> PaintRequest {
    PaintRequest {
        prompt: "a fox".into(),
        sheets: vec![sheet(PNG, "fox"), sheet(JPEG, "owl"), sheet(PNG, "bat")],
    }
}

/// The message, after checking what must hold for every failure.
fn failure(server: &StandIn, painter: &GeminiPainter) -> String {
    let message = painter.paint(&request()).unwrap_err().to_string();
    assert_eq!(server.received().len(), 1, "tried again: {message}");
    assert!(!message.contains(KEY), "{message}");
    assert!(!message.contains('\n'), "{message}");
    message
}

fn refusal(status: u16, code: &str, message: &str) -> String {
    let body = json!({"error": {"code": code, "message": message}}).to_string();
    let server = StandIn::start(Answer::Reply(status, body));
    failure(&server, &painter(server.url()))
}

#[test]
fn sends_the_prompt_and_the_sheets_in_order() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let server = StandIn::drawing(JPEG);
    let painting = painter(server.url()).paint(&request()).unwrap();
    assert_eq!(painting.image.format, ImageFormat::Jpeg);
    assert_eq!(painting.image.bytes, JPEG);
    // 1400 in, 10 of text and 200 of thinking, 1680 of picture.
    assert_eq!(painting.cost, Cost::micros(2_100 + 1_575 + 50_400));

    let received = server.received();
    assert_eq!(received.len(), 1);
    let head = received[0].head.to_lowercase();
    assert!(head.starts_with("post /v1beta/interactions http/1.1\r\n"));
    assert!(head.contains(&format!("x-goog-api-key: {KEY}\r\n")));
    assert!(head.contains("api-revision: 2026-05-20\r\n"));
    let image = |mime: &str, image: &Image| json!({"type": "image", "mime_type": mime, "data": STANDARD.encode(&image.bytes)});
    let sheets = request().sheets;
    assert_eq!(
        received[0].body,
        json!({
            "model": "gemini-nano-banana-3",
            "input": [
                {"type": "text", "text": "a fox"},
                image("image/png", &sheets[0]),
                image("image/jpeg", &sheets[1]),
                image("image/png", &sheets[2]),
            ],
            "response_format": {
                "type": "image",
                "mime_type": "image/jpeg",
                "aspect_ratio": "16:9",
                "image_size": "2K",
            },
            "store": false,
        })
    );
}

#[test]
fn without_a_key_nothing_is_sent() {
    let server = StandIn::drawing(JPEG);
    let painter = GeminiPainter::new(Arc::new(MemoryKeys::default())).at(server.url());
    for error in [
        painter.ready().unwrap_err(),
        painter.paint(&request()).unwrap_err(),
    ] {
        assert!(error.to_string().contains("no Gemini API key"), "{error}");
    }
    assert!(server.received().is_empty());
}

#[test]
fn each_refusal_has_its_own_message() {
    for (status, code, expected) in [
        (401, "authentication", "rejected the API key"),
        (403, "permission_denied", "does not let this API key"),
        (402, "payment_required", "no credit left"),
        (400, "failed_precondition", "billing"),
        (429, "quota_exceeded", "quota for today"),
        (429, "rate_limit_exceeded", "too many requests"),
        (400, "safety", "filters refused"),
        (400, "image_prohibited_content", "filters refused"),
        (400, "no_image", "could not make a picture"),
        (400, "invalid_request", "did not accept"),
        (503, "service_unavailable", "too busy"),
    ] {
        let message = refusal(status, code, "Some detail.");
        assert!(message.contains(expected), "{message}");
        assert!(message.contains(&format!("[{code}]: Some detail. Nothing was charged")));
    }
}

#[test]
fn an_echoed_key_and_extra_lines_are_removed() {
    let message = refusal(401, "authentication", &format!("Bad\nkey {KEY} given"));
    assert!(message.contains("Bad key [key] given"), "{message}");
    // Cutting a long message must not leave half a key behind.
    let long = format!("{}{KEY}", "x".repeat(195));
    let message = refusal(401, "authentication", &long);
    assert!(!message.contains("test"), "{message}");
}

#[test]
fn the_older_shape_of_a_bad_key_error_is_understood() {
    let error = json!({"code": 400, "status": "INVALID_ARGUMENT", "message": "API key not valid."});
    let server = StandIn::start(Answer::Reply(400, json!({"error": error}).to_string()));
    let message = failure(&server, &painter(server.url()));
    assert!(message.contains("rejected the API key"), "{message}");
    assert!(message.contains("[invalid_argument]"), "{message}");
}

#[test]
fn odd_usage_never_loses_a_picture() {
    let picture = json!({"type": "image", "data": "/9j/4A=="});
    let body = json!({
        "steps": [{"type": "model_output", "content": [picture]}],
        "usage": {"total_output_tokens": null},
    });
    let server = StandIn::start(Answer::Reply(200, body.to_string()));
    let painter = painter(server.url());
    let painting = painter.paint(&request()).unwrap();
    assert_eq!(painting.cost, painter.estimate(3));
}

#[test]
fn an_error_page_that_is_not_json_still_reads_well() {
    let server = StandIn::start(Answer::Reply(502, "<html>\nBad gateway</html>".into()));
    let message = failure(&server, &painter(server.url()));
    assert!(message.contains("try again later [HTTP 502]"), "{message}");
}

#[test]
fn a_redirect_is_not_followed() {
    let server = StandIn::start(Answer::Reply(307, String::new()));
    let message = failure(&server, &painter(server.url()));
    assert!(message.contains("[HTTP 307]"), "{message}");
}

#[test]
fn a_reply_without_a_usable_picture_may_have_been_charged() {
    let output = |content| json!({"steps": [{"type": "model_output", "content": content}]});
    let text = output(json!([{"type": "text", "text": "I cannot draw that."}]));
    let broken = output(json!([{"type": "image", "data": "AAAA"}]));
    let blocked =
        json!({"status": "failed", "errors": [{"code": "image_safety", "message": "Blocked"}]});
    for (body, expected) in [
        (text.to_string(), "without a picture: I cannot draw that."),
        ("{}".into(), "without a picture."),
        (broken.to_string(), "cannot be opened"),
        (blocked.to_string(), "filters refused"),
        ("not json".into(), "could not be read"),
    ] {
        let server = StandIn::start(Answer::Reply(200, body));
        let message = failure(&server, &painter(server.url()));
        assert!(message.contains(expected), "{message}");
        assert!(message.contains("may have been charged"), "{message}");
    }
}

#[test]
fn no_connection_costs_nothing_but_a_broken_one_might() {
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", free.local_addr().unwrap());
    drop(free);
    let message = painter(&url).paint(&request()).unwrap_err().to_string();
    assert!(message.contains("cannot reach Google"), "{message}");
    assert!(message.contains("Nothing was charged"), "{message}");

    let server = StandIn::start(Answer::HangUp);
    let message = failure(&server, &painter(server.url()));
    assert!(message.contains("connection to Google broke"), "{message}");
    assert!(message.contains("may have been charged"), "{message}");

    let server = StandIn::start(Answer::Silence);
    let hurried = painter(server.url()).waiting(Duration::from_millis(500));
    let message = failure(&server, &hurried);
    assert!(message.contains("took too long"), "{message}");
    assert!(message.contains("may have been charged"), "{message}");
}

#[test]
fn sheets_gemini_cannot_take_are_caught_before_sending() {
    let server = StandIn::drawing(JPEG);
    let painter = painter(server.url());
    let with = |sheet| PaintRequest {
        prompt: "a fox".into(),
        sheets: vec![sheet],
    };
    let svg = painter.paint(&with(sheet(b"<svg", "/>"))).unwrap_err();
    assert!(svg.to_string().contains("sheet 1 is an SVG"), "{svg}");
    let huge = painter
        .paint(&with(sheet(PNG, &"x".repeat(16_000_000))))
        .unwrap_err();
    assert!(huge.to_string().contains("too big together"), "{huge}");
    assert!(server.received().is_empty());
}

#[test]
fn the_most_sheets_a_scene_may_have_fit_in_one_request() {
    let server = StandIn::drawing(JPEG);
    let painter = painter(server.url());
    let heaviest = "x".repeat(painter.sheet_limit().bytes - PNG.len());
    let most = domain::MAX_CHARACTERS + domain::MAX_OBJECT_SHEETS;
    let request = PaintRequest {
        prompt: "a fox ".repeat(10_000),
        sheets: vec![sheet(PNG, &heaviest); most],
    };
    painter.paint(&request).unwrap();
    assert_eq!(server.received().len(), 1);
}
