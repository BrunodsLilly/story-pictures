//! A local server that plays Google's part in tests.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

#[derive(Clone)]
pub enum Answer {
    Reply(u16, String),
    /// Takes the request, then closes the line.
    HangUp,
    /// Takes the request and never answers.
    Silence,
}

#[derive(Debug, Clone)]
pub struct Received {
    /// The request line and headers, as sent.
    pub head: String,
    pub body: Value,
}

pub struct StandIn {
    url: String,
    received: Arc<Mutex<Vec<Received>>>,
}

impl StandIn {
    /// Answers every request the same way, so a retry would be counted.
    pub fn start(answer: Answer) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let received = Arc::new(Mutex::new(Vec::new()));
        let log = received.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                serve(stream.unwrap(), &answer, &log);
            }
        });
        Self { url, received }
    }

    /// Draws this picture for every request.
    pub fn drawing(picture: &[u8]) -> Self {
        Self::start(Answer::Reply(200, picture_reply(picture)))
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn received(&self) -> Vec<Received> {
        self.received.lock().unwrap().clone()
    }
}

/// A reply in the documented shape: thinking first, then the picture.
pub fn picture_reply(picture: &[u8]) -> String {
    let image = |bytes: &[u8]| json!({"type": "image", "mime_type": "image/jpeg", "data": STANDARD.encode(bytes)});
    json!({
        "id": "v1_test",
        "model": "gemini-nano-banana-3",
        "object": "interaction",
        "status": "completed",
        "steps": [
            {"type": "thought", "signature": "x", "summary": [image(b"a draft")]},
            {"type": "model_output", "content": [
                {"type": "text", "text": "Here it is."},
                image(picture),
            ]},
        ],
        "usage": {
            "total_input_tokens": 1400,
            "total_output_tokens": 1690,
            "output_tokens_by_modality": [
                {"modality": "text", "tokens": 10},
                {"modality": "image", "tokens": 1680},
            ],
            "total_thought_tokens": 200,
            "total_tokens": 3290,
        },
    })
    .to_string()
}

fn serve(stream: TcpStream, answer: &Answer, log: &Mutex<Vec<Received>>) {
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        if reader.read_line(&mut head).unwrap() == 0 {
            return;
        }
    }
    let length = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map_or(0, |(_, value)| value.trim().parse().unwrap());
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    log.lock().unwrap().push(Received {
        head,
        body: serde_json::from_slice(&body).unwrap(),
    });
    match answer {
        Answer::Reply(status, text) => {
            let reply = format!(
                "HTTP/1.1 {status} Test\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n{text}",
                text.len()
            );
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
        }
        Answer::HangUp => {}
        Answer::Silence => thread::sleep(Duration::from_secs(60)),
    }
}
