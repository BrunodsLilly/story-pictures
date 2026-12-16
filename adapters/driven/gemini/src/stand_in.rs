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
        Self::answering(move |_| answer.clone())
    }

    /// Answers each request as `answer` says, given its body.
    pub fn answering(mut answer: impl FnMut(&Value) -> Answer + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let received = Arc::new(Mutex::new(Vec::new()));
        let log = received.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                serve(stream.unwrap(), &mut answer, &log);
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

/// What the thinking model replies when it only says something.
pub fn says(text: &str) -> String {
    let content = json!([{"type": "text", "text": text}]);
    thinking_reply(
        "completed",
        vec![json!({"type": "model_output", "content": content})],
    )
}

/// What it replies when it uses tools: each with its id, name and arguments.
pub fn calls(calls: &[(&str, &str, Value)]) -> String {
    let steps = calls.iter().map(|(id, name, arguments)| {
        json!({"type": "function_call", "id": id, "name": name, "arguments": arguments})
    });
    thinking_reply("requires_action", steps.collect())
}

/// A reply in the documented shape: 500 tokens in, 300 out, 700 of thinking.
pub fn thinking_reply(status: &str, mut steps: Vec<Value>) -> String {
    steps.insert(0, json!({"type": "thought", "signature": "c2lnbmVk+/="}));
    json!({
        "id": "v1_test",
        "model": "gemini-4-hydrogen",
        "object": "interaction",
        "status": status,
        "steps": steps,
        "usage": {
            "total_input_tokens": 500,
            "total_output_tokens": 300,
            "total_thought_tokens": 700,
            "total_cached_tokens": 0,
            "total_tool_use_tokens": 0,
            "total_tokens": 1500,
        },
    })
    .to_string()
}

fn serve(stream: TcpStream, answer: &mut impl FnMut(&Value) -> Answer, log: &Mutex<Vec<Received>>) {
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
    let body = serde_json::from_slice(&body).unwrap();
    let answer = answer(&body);
    log.lock().unwrap().push(Received { head, body });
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
