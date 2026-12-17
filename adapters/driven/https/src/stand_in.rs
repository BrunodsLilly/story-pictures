//! A local server that plays a provider's part in tests.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use ports::thinking;
use serde_json::{Value, json};

#[derive(Clone)]
pub enum Answer {
    Reply(u16, String),
    /// Takes the request, then closes the line.
    HangUp,
    /// Starts a good reply, then closes the line before its end.
    Half(String),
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

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn received(&self) -> Vec<Received> {
        self.received.lock().unwrap().clone()
    }
}

/// An address where nobody answers.
pub fn nobody() -> String {
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", free.local_addr().unwrap())
}

/// The input of a tool, as a model writes it.
pub fn written(input: &thinking::Value) -> Value {
    match input {
        thinking::Value::Nothing => Value::Null,
        thinking::Value::Truth(truth) => json!(truth),
        thinking::Value::Number(number) => json!(*number as i64),
        thinking::Value::Text(text) => json!(text),
        thinking::Value::List(items) => items.iter().map(written).collect(),
        thinking::Value::Fields(fields) => fields
            .iter()
            .map(|(name, value)| (name.clone(), written(value)))
            .collect(),
    }
}

/// An answer that is streamed, each event with its `type`.
pub fn streamed(events: &[Value]) -> String {
    let one = |event: &Value| {
        let name = event["type"].as_str().unwrap_or_default();
        format!("event: {name}\ndata: {event}\n\n")
    };
    events.iter().map(one).collect()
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
    let mut reply = |status: u16, text: &str, length: usize| {
        let reply = format!(
            "HTTP/1.1 {status} Test\r\ncontent-type: application/json\r\n\
             content-length: {length}\r\nconnection: close\r\n\r\n{text}"
        );
        reader.get_mut().write_all(reply.as_bytes()).unwrap();
    };
    match answer {
        Answer::Reply(status, text) => reply(status, &text, text.len()),
        Answer::Half(text) => reply(200, &text, text.len() * 2),
        Answer::HangUp => {}
        Answer::Silence => thread::sleep(Duration::from_secs(60)),
    }
}
