use std::collections::HashSet;

use crate::{
    driven::{ThinkError, Thinker},
    thinking::{Charge, Field, Shape, Stop, ThinkRequest, Tool, ToolCall, ToolResult, Turn, Value},
};

/// What the model behind an adapter is made to do, once for each request.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Says(String),
    Calls(Vec<ToolCall>),
    /// Runs out of room in the middle of a call.
    CutOff,
    Refuses,
    /// Writes a call that cannot be read.
    BadCall,
    /// The line breaks after the request was sent.
    Lost,
}

fn request(text: &str) -> ThinkRequest {
    ThinkRequest {
        instructions: "You count birds.".into(),
        tools: vec![Tool {
            name: "count",
            about: "Writes down what was seen.",
            input: vec![
                Field {
                    name: "birds",
                    about: "Each kind once.",
                    shape: Shape::List(Box::new(Shape::Fields(vec![
                        Field {
                            name: "kind",
                            about: "Which bird.",
                            shape: Shape::OneOf(vec!["owl", "wren"]),
                            required: true,
                        },
                        Field {
                            name: "number",
                            about: "How many.",
                            shape: Shape::Whole,
                            required: true,
                        },
                    ]))),
                    required: true,
                },
                Field {
                    name: "note",
                    about: "Anything odd.",
                    shape: Shape::Text,
                    required: false,
                },
            ],
        }],
        turns: vec![Turn::Person(text.into())],
        most_output: 1_000,
    }
}

fn call(id: &str, note: &str) -> ToolCall {
    let bird = |kind: &str, number| {
        Value::Fields(vec![
            ("kind".into(), Value::Text(kind.into())),
            ("number".into(), Value::Number(number)),
        ])
    };
    ToolCall {
        id: id.into(),
        name: "count".into(),
        input: Value::Fields(vec![
            (
                "birds".into(),
                Value::List(vec![bird("owl", 2.0), bird("wren", 0.0)]),
            ),
            ("note".into(), Value::Text(note.into())),
        ]),
    }
}

/// The fields of an object have no order.
fn same(one: &Value, other: &Value) -> bool {
    match (one, other) {
        (Value::Fields(a), Value::Fields(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(name, v)| other.field(name).is_some_and(|w| same(v, w)))
        }
        (Value::List(a), Value::List(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(v, w)| same(v, w))
        }
        _ => one == other,
    }
}

/// `start` gives a thinker whose model makes these replies, one after the other.
pub fn thinker(start: &dyn Fn(Vec<Reply>) -> Box<dyn Thinker>) {
    answers_and_uses_tools(start);
    stops_that_are_no_answer(start);
    says_the_most_it_can_cost(start);
}

fn answers_and_uses_tools(start: &dyn Fn(Vec<Reply>) -> Box<dyn Thinker>) {
    let note = "a \"cue\" with 'quotes', {braces},\nlines and ümläuts";
    let calls = vec![call("a-1", note), call("b-2", "")];
    let thinker = start(vec![
        Reply::Calls(calls.clone()),
        Reply::Calls(vec![call("c-3", "again")]),
        Reply::Says("Two owls.".into()),
        Reply::Says("Still two.".into()),
    ]);
    thinker.ready().unwrap();
    assert!(!thinker.model().is_empty());

    let mut request = request("How many birds?");
    let mut ids = HashSet::new();
    for expected in [calls, vec![call("c-3", "again")]] {
        let thought = thinker.think(&request).unwrap();
        assert_eq!(thought.stop, Stop::WantsTools);
        assert_eq!(thought.turn.calls.len(), expected.len());
        for (got, wanted) in thought.turn.calls.iter().zip(&expected) {
            assert_eq!(got.name, wanted.name);
            assert!(same(&got.input, &wanted.input), "{:?}", got.input);
            assert!(ids.insert(got.id.clone()), "{} came twice", got.id);
        }
        let results = thought.turn.calls.iter().map(|call| ToolResult {
            call: call.id.clone(),
            name: call.name.clone(),
            text: "written \"down\"".into(),
            failed: call.id.starts_with('b'),
        });
        let results = Turn::Results(results.collect());
        request.turns.push(Turn::Model(thought.turn));
        request.turns.push(results);
    }
    let thought = thinker.think(&request).unwrap();
    assert_eq!(thought.stop, Stop::Done);
    assert_eq!(thought.turn.text, "Two owls.");
    assert!(thought.turn.calls.is_empty());
    request.turns.push(Turn::Model(thought.turn));
    request.turns.push(Turn::Person("Are you sure?".into()));
    request.turns.push(Turn::Person("Look again.".into()));
    let thought = thinker.think(&request).unwrap();
    assert_eq!(thought.turn.text, "Still two.");
}

fn stops_that_are_no_answer(start: &dyn Fn(Vec<Reply>) -> Box<dyn Thinker>) {
    let stopped = |reply| {
        let thought = start(vec![reply]).think(&request("Count.")).unwrap();
        // Nobody may run half a call.
        assert!(thought.turn.calls.is_empty(), "{:?}", thought.stop);
        thought.stop
    };
    assert_eq!(stopped(Reply::CutOff), Stop::CutOff);
    assert!(matches!(stopped(Reply::Refuses), Stop::Refused(why) if !why.is_empty()));
    assert!(matches!(stopped(Reply::BadCall), Stop::BadCall(why) if !why.is_empty()));

    // Asking again must be somebody's decision, so the next reply is still there.
    let thinker = start(vec![Reply::Lost, Reply::Says("Here.".into())]);
    let error = thinker.think(&request("Count.")).unwrap_err();
    assert!(matches!(error, ThinkError::MaybeCharged(_)), "{error}");
    let thought = thinker.think(&request("Count.")).unwrap();
    assert_eq!(thought.turn.text, "Here.");
}

fn says_the_most_it_can_cost(start: &dyn Fn(Vec<Reply>) -> Box<dyn Thinker>) {
    for reply in [Reply::Says("Two.".into()), Reply::CutOff, Reply::Refuses] {
        let thinker = start(vec![reply]);
        let request = request("Count.");
        let most = thinker.most(&request);
        match (thinker.think(&request).unwrap().charge, most) {
            (Charge::Money(cost), Charge::Money(most)) => assert!(cost <= most),
            (charge, most) => assert_eq!(charge, most),
        }
    }
    let thinker = start(vec![]);
    let small = request("Count.");
    let long = request(&"Count them all. ".repeat(1_000));
    let mut wordy = small.clone();
    wordy.most_output *= 10;
    for larger in [&long, &wordy] {
        match (thinker.most(&small), thinker.most(larger)) {
            (Charge::Money(small), Charge::Money(larger)) => assert!(small <= larger),
            (small, larger) => assert_eq!(small, larger),
        }
    }
}
