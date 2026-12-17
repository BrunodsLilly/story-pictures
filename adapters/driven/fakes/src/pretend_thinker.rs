use domain::Cost;
use ports::{
    driven::{PortResult, ThinkError, Thinker},
    thinking::{Charge, ModelTurn, Stop, ThinkRequest, Thought, ToolCall, Turn, Value},
};

/// Plays the language model, so the whole agent can run for free. It understands
/// nothing: it cuts any text to the wanted pace, keeps a page whole that is marked as
/// one picture, puts one made-up character in every scene, and adds whatever the person
/// says to that character's looks.
///
/// It reads what the agent's tool `read_book` gives, so a change there may need
/// one here. The agent's tests run it.
pub struct PretendThinker;

const WHO: &str = "someone";

impl Thinker for PretendThinker {
    fn model(&self) -> &str {
        "pretend"
    }

    fn ready(&self) -> PortResult<()> {
        Ok(())
    }

    fn most(&self, _request: &ThinkRequest) -> Charge {
        Charge::Money(Cost::ZERO)
    }

    fn think(&self, request: &ThinkRequest) -> Result<Thought, ThinkError> {
        let number = request.turns.len();
        let (text, calls) = match request.turns.last() {
            Some(Turn::Results(results)) if results[0].name == "read_book" => {
                let wish = request.turns.iter().rev().find_map(|turn| match turn {
                    Turn::Person(text) => Some(wish(text)),
                    _ => None,
                });
                (String::new(), plan(&results[0].text, wish.flatten()))
            }
            Some(Turn::Results(results)) => {
                let failed = results.iter().any(|r| r.failed);
                (tell(failed, has_pages(request)), vec![])
            }
            _ => (String::new(), vec![("read_book", Value::Fields(vec![]))]),
        };
        let stop = if calls.is_empty() {
            Stop::Done
        } else {
            Stop::WantsTools
        };
        let calls = (1..).zip(calls).map(|(i, (name, input))| ToolCall {
            id: format!("call-{number}-{i}"),
            name: name.to_owned(),
            input,
        });
        Ok(Thought {
            turn: ModelTurn {
                text,
                calls: calls.collect(),
                original: String::new(),
            },
            stop,
            charge: Charge::Money(Cost::ZERO),
        })
    }
}

/// What the person typed, if this is from them and not only from the app.
fn wish(text: &str) -> Option<&str> {
    text.split_once(" says:\n").map(|(_, wish)| wish)
}

/// Whether the app marked the author's pages.
fn has_pages(request: &ThinkRequest) -> bool {
    request.turns.iter().any(|turn| match turn {
        Turn::Results(results) => results.iter().any(|r| r.text.contains("\nPage 1, ")),
        _ => false,
    })
}

fn tell(failed: bool, pages: bool) -> String {
    let text = if failed {
        "I only pretend to think, and the app did not take my plan."
    } else if pages {
        "I only pretend to think: I made one picture of each short page, cut long ones by \
         counting words, and made up someone."
    } else {
        "I only pretend to think: I cut the text by counting words, and made up someone."
    };
    text.to_owned()
}

fn plan(book: &str, wish: Option<&str>) -> Vec<(&'static str, Value)> {
    let saved = |label: &str| book.lines().find_map(|line| line.strip_prefix(label));
    let looks = saved("- someone (").and_then(|line| line.split_once(": "));
    let looks = match (looks, wish) {
        (Some((_, looks)), Some(wish)) => format!("{looks}; {wish}"),
        (Some((_, looks)), None) => looks.to_owned(),
        (None, _) => "a small round someone in a yellow coat".to_owned(),
    };
    let cast = object(vec![
        (
            "title",
            text(saved("Saved title: ").unwrap_or("A pretend plan")),
        ),
        (
            "style",
            text(saved("Saved style: ").unwrap_or("plain cards")),
        ),
        (
            "cast",
            Value::List(vec![object(vec![
                ("id", text(WHO)),
                ("kind", text("character")),
                ("name", text("Someone")),
                ("description", text(&looks)),
            ])]),
        ),
    ]);
    let mut calls = vec![("save_cast", cast)];
    if book.contains("No scenes are saved yet.") {
        calls.push(("save_scenes", scenes(book)));
    }
    calls
}

/// The pieces in groups of about as many words as the book asks for. A page starts a
/// new group, and stays whole if it is one picture.
fn scenes(book: &str) -> Value {
    let pace = number_after(book, "About ").unwrap_or(40);
    let mut groups: Vec<(Vec<(usize, &str)>, usize)> = Vec::new();
    let (mut new_page, mut whole) = (false, false);
    for line in book.lines() {
        if line.starts_with("Page ") {
            (new_page, whole) = (true, line.ends_with(", one picture:"));
        }
        if !line.starts_with('[') {
            continue;
        }
        let Some((head, words)) = line.split_once(") ") else {
            continue;
        };
        let (Some(piece), Some(count)) = (number_after(head, "["), number_after(head, "(")) else {
            continue;
        };
        match groups.last_mut() {
            // Up to the nearest end to the pace.
            Some((pieces, total)) if !new_page && (whole || *total + count / 2 <= pace) => {
                pieces.push((piece, words));
                *total += count;
            }
            _ => groups.push((vec![(piece, words)], count)),
        }
        new_page = false;
    }
    let scenes = (1..).zip(&groups).filter_map(|(number, (pieces, _))| {
        let ((first, begins), (last, ends)) = (pieces.first()?, pieces.last()?);
        let begins: Vec<_> = begins.split_whitespace().take(8).collect();
        let ends: Vec<_> = ends
            .split_whitespace()
            .filter(|w| w.contains(char::is_alphanumeric))
            .collect();
        let cue = &ends[ends.len().saturating_sub(4)..];
        Some(object(vec![
            ("first", Value::Number(*first as f64)),
            ("last", Value::Number(*last as f64)),
            (
                "moment",
                text(&format!("Picture {number}: {}", begins.join(" "))),
            ),
            ("cue", text(&cue.join(" "))),
            ("who", Value::List(vec![text(WHO)])),
        ]))
    });
    object(vec![("scenes", Value::List(scenes.collect()))])
}

fn number_after(text: &str, label: &str) -> Option<usize> {
    let (_, rest) = text.split_once(label)?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn object(fields: Vec<(&str, Value)>) -> Value {
    Value::Fields(fields.into_iter().map(|(n, v)| (n.to_owned(), v)).collect())
}

fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}
