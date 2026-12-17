use std::collections::VecDeque;

use domain::{Cost, SceneId, SceneName, Slug, Story, Subject};
use ports::{
    driving::{BookText, Drawings, PlacedScene, QuoteId, Step},
    thinking::{ThinkRequest, Turn},
};

use crate::{tools, words};

/// Answers of the model before a person must step in.
pub const MOST_TURNS: u32 = 12;
/// Answers in a row with nothing to use in them.
pub const MOST_SPOILED: u32 = 3;
/// The most tokens for one answer, thinking included. A long book has about 200
/// scenes of about 100 tokens.
const MOST_OUTPUT: u32 = 32_768;

/// One person's work on one text. Only the conversation and the wishes in it are
/// kept here: whatever was made is in the library.
pub struct Run {
    pub text: BookText,
    turns: Vec<Turn>,
    /// The model is to answer next.
    pub thinking: bool,
    /// The person was told that it will.
    pub told: bool,
    pub turns_left: u32,
    pub spoiled: u32,
    /// What to show before anything else is done.
    pub show: VecDeque<Step>,
    pub question: Option<String>,
    pub trouble: Option<String>,
    /// Asked for although there is one already.
    pub redo_sheets: Vec<Slug>,
    pub redo_pictures: Vec<SceneId>,
    pub quote: Option<Quoted>,
    /// The plan as the person saw it last.
    pub seen: Option<(Story, Vec<PlacedScene>)>,
    /// What the person has in front of them, for the model.
    pub at: String,
}

/// Work that the person was shown a price for.
pub struct Quoted {
    pub id: QuoteId,
    pub cost: Cost,
    pub drawings: Drawings,
    pub done: usize,
}

impl Run {
    pub fn new(text: BookText) -> Self {
        Self {
            text,
            turns: Vec::new(),
            thinking: false,
            told: false,
            turns_left: MOST_TURNS,
            spoiled: 0,
            show: VecDeque::new(),
            question: None,
            trouble: None,
            redo_sheets: Vec::new(),
            redo_pictures: Vec::new(),
            quote: None,
            seen: None,
            at: "the parent has just opened the book.".into(),
        }
    }

    /// The model has not heard anything yet.
    pub fn is_new(&self) -> bool {
        self.turns.is_empty()
    }

    /// Adds to the conversation, and lets the model answer.
    pub fn tell(&mut self, text: String) {
        self.turns.push(Turn::Person(text));
        self.thinking = true;
        self.told = false;
    }

    pub fn add(&mut self, turn: Turn) {
        self.turns.push(turn);
    }

    /// The model gets its full number of turns again.
    pub fn refresh(&mut self) {
        self.turns_left = MOST_TURNS;
        self.spoiled = 0;
        self.trouble = None;
    }

    pub fn request(&self) -> ThinkRequest {
        ThinkRequest {
            instructions: words::instructions(self.text.audience),
            tools: tools::all(),
            turns: self.turns.clone(),
            most_output: MOST_OUTPUT,
        }
    }
}

/// Tells the model where the person is, from the app's own records.
pub fn place(step: &Step) -> Option<String> {
    let names = |subjects: &[Subject]| {
        let names: Vec<_> = subjects.iter().map(|s| s.slug.as_str()).collect();
        names.join(", ")
    };
    let ids = |scenes: &[SceneName]| {
        let ids: Vec<_> = scenes.iter().map(|s| s.id.as_str()).collect();
        ids.join(", ")
    };
    Some(match step {
        Step::Question(_) => "the parent answers your question.".into(),
        Step::Price(price) => match &price.drawings {
            Drawings::Sheets(subjects) => format!(
                "the parent sees the price for drawing these sheets, and has not accepted it: {}.",
                names(subjects)
            ),
            Drawings::Pictures(scenes) => format!(
                "the parent sees the price for drawing these pictures, and has not accepted it: \
                 {}.",
                ids(scenes)
            ),
        },
        Step::LookAtSheet { subject, .. } => format!(
            "the parent looks at the sheet for {}, and has not approved it.",
            subject.slug
        ),
        Step::Trouble(_) => "something went wrong, and the parent was told.".into(),
        Step::Finished(_) => "the booklet is finished, and the parent looks at it.".into(),
        Step::AllowThinking(_) => "the parent has not answered your last message yet.".into(),
        _ => return None,
    })
}
