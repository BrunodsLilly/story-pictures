//! Runs of the agent on the real core, with a scripted language model and a
//! pretend painter. A person's yes is always given here in the open, through
//! `person`, as a screen would.

mod bad_answers;
mod locks;
mod pretend;
mod toddler;
mod whole_run;

use std::sync::Arc;

use domain::{Audience, Cost, Image, Slug};
use fakes::{
    CuttingShrinker, Line, MemoryKeys, MemoryLibrary, MemoryPictures, PlainRenderer,
    PretendPainter, ScriptedThinker,
};
use person::{AcceptCost, AllowChanges, AllowThinking, ApproveSheets};
use ports::{
    driving::{BookText, Drawings, MakeBook, PlanBook, RunId, Step, ThinkingLimit},
    thinking::{ThinkRequest, ToolResult, Turn, Value},
};
use usecases::{Budgets, Quotes, UseCases};

use crate::{Agent, Runs};

/// Nine pieces, 47 words.
const TEXT: &str = "\
Fen the fox woke under the old oak. She stretched, and she yawned. \"Good morning,\" \
said Odile the owl.\n\nThey went to the river. The water was *cold*. A red boat came by. \
\"Hop in!\" called Fen.\n\nThe boat rocked them all the way home. Good night.\n";

const PRICE: u64 = 50_400;
const COST: u64 = 20_000;
const MOST: u64 = 100_000;

fn slug(text: &str) -> Slug {
    Slug::parse(text).unwrap()
}

fn text() -> BookText {
    BookText {
        story: slug("fen"),
        session: 1,
        text: TEXT.into(),
        audience: Audience::Child,
        pace: 13,
    }
}

/// Everything that stays when the app is started again.
#[derive(Clone, Default)]
struct Disk {
    library: Arc<MemoryLibrary>,
    pictures: Arc<MemoryPictures>,
}

fn agent(app: &Arc<UseCases>) -> Agent {
    Agent {
        think: app.clone(),
        plan: app.clone(),
        scenes: app.clone(),
        sheets: app.clone(),
        draw: app.clone(),
        draw_sheets: app.clone(),
        booklet: app.clone(),
        runs: Runs::default(),
    }
}

struct Desk {
    agent: Agent,
    app: Arc<UseCases>,
    thinker: Arc<ScriptedThinker>,
    painter: Arc<PretendPainter>,
    disk: Disk,
    run: RunId,
}

impl Desk {
    /// Starts the app, and a run that may think as much as it likes.
    fn open(lines: Vec<Line>) -> Self {
        let desk = Self::at(Disk::default(), lines, PretendPainter::costing(PRICE));
        desk.allow(1_000 * MOST);
        desk
    }

    fn at(disk: Disk, lines: Vec<Line>, painter: PretendPainter) -> Self {
        let thinker = ScriptedThinker::new(lines).costing(Cost::micros(COST), Cost::micros(MOST));
        Self::with(disk, thinker, painter)
    }

    fn with(disk: Disk, thinker: ScriptedThinker, painter: PretendPainter) -> Self {
        let thinker = Arc::new(thinker);
        let painter = Arc::new(painter);
        let app = Arc::new(UseCases {
            library: disk.library.clone(),
            pictures: disk.pictures.clone(),
            shrinker: Arc::new(CuttingShrinker),
            painter: Some(painter.clone()),
            thinker: Some(thinker.clone()),
            renderer: Arc::new(PlainRenderer),
            keys: Arc::new(MemoryKeys::default()),
            quotes: Quotes::default(),
            budgets: Budgets::default(),
        });
        let agent = agent(&app);
        let run = agent.start(text()).unwrap();
        Self {
            agent,
            app,
            thinker,
            painter,
            disk,
            run,
        }
    }

    fn allow(&self, micros: u64) {
        let limit = ThinkingLimit::UpTo(Cost::micros(micros));
        self.app.allow(&self.run, limit).unwrap();
    }

    fn next(&self) -> Step {
        self.agent.next(&self.run).unwrap()
    }

    fn say(&self, words: &str) {
        self.agent.say(&self.run, words).unwrap();
        self.app.allow_changes(&self.run).unwrap();
    }

    /// Goes on until the agent waits for the person. Returns that step, and those
    /// that went by.
    fn go_on(&self) -> (Step, Vec<Step>) {
        let mut passed = Vec::new();
        for _ in 0..100 {
            let step = self.next();
            if waits(&step) {
                // It waits, however often it is asked.
                assert_eq!(self.next(), step);
                return (step, passed);
            }
            passed.push(step);
        }
        panic!("it never waits: {passed:?}");
    }

    fn stop(&self) -> Step {
        self.go_on().0
    }

    /// Says yes to whatever is asked, until the book is done or something else
    /// comes up.
    fn agree(&self) -> Step {
        for _ in 0..50 {
            match self.stop() {
                Step::Price(price) => self.app.accept_cost(&price.quote, price.cost).unwrap(),
                Step::LookAtSheet { subject, file } => {
                    self.app
                        .approve(&text().story, &subject.slug, &file)
                        .unwrap();
                }
                other => return other,
            }
        }
        panic!("it never ends");
    }

    fn pictures_drawn(&self) -> usize {
        self.painter.requests().len()
    }

    /// What the tools answered to the model's turn number `turn`, from 1.
    fn results(&self, turn: usize) -> Vec<ToolResult> {
        let requests = self.thinker.requests();
        match requests[turn].turns.last().unwrap() {
            Turn::Results(results) => results.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn last_request(&self) -> ThinkRequest {
        self.thinker.requests().pop().unwrap()
    }

    /// The words in the library are the author's.
    fn check_words(&self) {
        let book = self.app.book(&text()).unwrap();
        let words: String = book
            .scenes
            .into_iter()
            .map(|s| s.scene.text.unwrap())
            .collect();
        assert_eq!(words, TEXT);
    }
}

fn waits(step: &Step) -> bool {
    !matches!(
        step,
        Step::Thinking
            | Step::Planned(_)
            | Step::Said(_)
            | Step::SheetDrawn { .. }
            | Step::PictureDrawn { .. }
    )
}

fn sheets(step: &Step) -> Vec<String> {
    match step {
        Step::Price(price) => match &price.drawings {
            Drawings::Sheets(subjects) => subjects.iter().map(|s| s.slug.to_string()).collect(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

fn pictures(step: &Step) -> Vec<String> {
    match step {
        Step::Price(price) => match &price.drawings {
            Drawings::Pictures(scenes) => scenes.iter().map(|s| s.id.to_string()).collect(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

// What the model writes.

fn object(fields: &[(&str, Value)]) -> Value {
    Value::Fields(
        fields
            .iter()
            .map(|(n, v)| ((*n).into(), v.clone()))
            .collect(),
    )
}

fn t(text: &str) -> Value {
    Value::Text(text.into())
}

fn list(items: &[&str]) -> Value {
    Value::List(items.iter().map(|i| t(i)).collect())
}

fn member(id: &str, kind: &str, description: &str) -> Value {
    object(&[
        ("id", t(id)),
        ("kind", t(kind)),
        ("name", t(id)),
        ("description", t(description)),
    ])
}

fn cast_of(members: Vec<Value>) -> (&'static str, Value) {
    let input = object(&[
        ("title", t("Fen and Odile")),
        ("style", t("soft ink")),
        ("cast", Value::List(members)),
    ]);
    ("save_cast", input)
}

fn cast() -> (&'static str, Value) {
    cast_of(vec![
        member("fen", "character", "a young red fox"),
        member("odile", "character", "a round grey owl"),
        member("river", "place", "a slow green river"),
        member("boat", "thing", "a small red boat"),
    ])
}

fn scene(first: u32, last: u32, cue: &str, who: &[&str]) -> Value {
    object(&[
        ("first", Value::Number(first.into())),
        ("last", Value::Number(last.into())),
        ("moment", t(&format!("what is seen at {cue}"))),
        ("cue", t(cue)),
        ("who", list(who)),
    ])
}

fn scenes_of(scenes: Vec<Value>) -> (&'static str, Value) {
    ("save_scenes", object(&[("scenes", Value::List(scenes))]))
}

fn scenes() -> (&'static str, Value) {
    scenes_of(vec![
        scene(1, 3, "said Odile the owl", &["fen", "odile"]),
        scene(4, 7, "called Fen", &["fen", "odile", "river", "boat"]),
        scene(8, 9, "good night", &["fen", "odile", "boat"]),
    ])
}

/// A model that does its work well.
fn plan() -> Vec<Line> {
    vec![
        Line::Calls(vec![("read_book", Value::Fields(vec![]))]),
        Line::Calls(vec![cast(), scenes()]),
        Line::Says("Three pictures, from the oak to the way home.".into()),
    ]
}

fn and(mut lines: Vec<Line>, more: Vec<Line>) -> Vec<Line> {
    lines.extend(more);
    lines
}

fn image_text(image: &Image) -> String {
    String::from_utf8_lossy(&image.bytes).into_owned()
}
