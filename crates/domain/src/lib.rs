//! Types and rules. No network, no disk, no knowledge of any adapter.

mod audience;
mod cast;
mod image;
mod manuscript;
mod matching;
mod scene;
mod story;
mod values;
mod words;

pub use audience::{Audience, Pace};
pub use cast::{CastMember, MAX_CHARACTERS, MAX_OBJECT_SHEETS, cast, fits};
pub use image::{Image, ImageFormat, SizeLimit};
pub use manuscript::{MOST_WORDS, Manuscript, Page, PlannedScene, Span, count_words, far_off};
pub use matching::{Matched, match_scenes};
pub use scene::{RemovedScene, Scene, SceneId, SceneName, SceneRef, WrittenScene};
pub use story::{Attempt, NewAttempt, Session, Sheet, Story, Subject, SubjectKind};
pub use values::{ApiKey, Cost, PictureName, Provider, Slug, one_line, plain_text};
pub use words::{Block, Line, Run, words, words_by_line};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainError {
    #[error("'{0}' is not a valid short name: use lowercase letters, digits and hyphens")]
    BadSlug(String),
    #[error(
        "'{0}' is not a scene: give its number, or its id in lowercase letters, digits and \
         hyphens with at least one letter or hyphen"
    )]
    BadSceneId(String),
    #[error(
        "cannot tell if {} in the file is new or an edited version of one that has pictures ({}). \
         Add that id to it in the file, as in id = \"{}\", or an id of your own if it is new. \
         Nothing was changed",
        scene_list(.scenes), id_list(.saved), id_list(&.saved[..1.min(.saved.len())])
    )]
    UnclearScenes {
        scenes: Vec<u32>,
        saved: Vec<SceneId>,
    },
    #[error("a book cannot be for '{0}'")]
    BadAudience(String),
    #[error("'{0}' is not a valid picture name")]
    BadPictureName(String),
    #[error("{0} is empty")]
    Empty(String),
    #[error("{0} appears more than once")]
    Duplicate(String),
    #[error("scene {scene} uses '{subject}', which the story does not describe")]
    UnknownSubject { scene: u32, subject: Slug },
    #[error("scene {scene} features {count} characters; the most is {MAX_CHARACTERS}")]
    TooManyCharacters { scene: u32, count: usize },
    #[error(
        "scene {scene} needs {count} sheets for places and things; the most is {MAX_OBJECT_SHEETS}"
    )]
    TooManyObjectSheets { scene: u32, count: usize },
    #[error("scene {scene}: {subject} has no sheet yet")]
    MissingSheet { scene: u32, subject: Slug },
    #[error("scene {scene}: the sheet for {subject} is not approved yet")]
    UnapprovedSheet { scene: u32, subject: Slug },
    #[error("the text has {words} words, and one session takes {MOST_WORDS}: split it up")]
    TextTooLong { words: usize },
    #[error(
        "scene {scene} starts at piece {first}, and it must start at {expected}: the scenes use \
         every piece once and in order"
    )]
    WrongPiece {
        scene: u32,
        first: u32,
        expected: u32,
    },
    #[error(
        "the pieces are numbered 1 to {pieces}, so scene {scene} cannot go from {first} to {last}"
    )]
    BadSpan {
        scene: u32,
        first: u32,
        last: u32,
        pieces: u32,
    },
    #[error("{words} words at {pace} for each picture makes too many pictures: the most is {most}")]
    TooManyPictures { words: usize, pace: u32, most: u32 },
    #[error("a picture can go with {least} to {most} words, not {pace}")]
    BadPace { pace: u32, least: u32, most: u32 },
    #[error("{count} characters, places and things is too many at once: the most is {most}")]
    TooManySubjects { count: usize, most: usize },
    #[error("pieces {first} to {last} are in no scene")]
    PiecesLeft { first: u32, last: u32 },
    #[error(
        "the cue of scene {scene} is not in the words of that scene: copy a few that stand \
         together"
    )]
    CueNotInWords { scene: u32 },
    #[error("{what} has {letters} letters; the most is {most}")]
    TooLong {
        what: String,
        letters: usize,
        most: usize,
    },
    /// Never says what was typed.
    #[error("that is not an API key: it is empty, or has spaces or unusual characters in it")]
    BadApiKey,
}

fn scene_list(scenes: &[u32]) -> String {
    let numbers: Vec<_> = scenes.iter().map(|n| format!("scene {n}")).collect();
    numbers.join(", ")
}

fn id_list(ids: &[SceneId]) -> String {
    let ids: Vec<_> = ids.iter().map(SceneId::as_str).collect();
    ids.join(", ")
}
