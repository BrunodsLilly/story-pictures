use std::{fmt, str::FromStr};

use crate::{DomainError, Slug};

/// What a scene is known by for good, wherever it stands in the session.
/// Pictures belong to it. Never only digits, so it cannot be taken for a number.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SceneId(Slug);

impl SceneId {
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        match Slug::parse(text) {
            Ok(slug) if !only_digits(text) => Ok(Self(slug)),
            _ => Err(DomainError::BadSceneId(text.to_owned())),
        }
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Display for SceneId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

fn only_digits(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
}

/// How a user points at a scene: by its place now, or by its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SceneRef {
    Number(u32),
    Id(SceneId),
}

impl FromStr for SceneRef {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, DomainError> {
        if only_digits(text) {
            let number = text.parse();
            number
                .map(Self::Number)
                .map_err(|_| DomainError::BadSceneId(text.to_owned()))
        } else {
            SceneId::parse(text).map(Self::Id)
        }
    }
}

impl fmt::Display for SceneRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(number) => write!(f, "scene {number}"),
            Self::Id(id) => write!(f, "scene called {id}"),
        }
    }
}

impl From<SceneName> for SceneRef {
    fn from(name: SceneName) -> Self {
        Self::Id(name.id)
    }
}

/// Both ways to point at a scene, to show which number is which.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneName {
    pub number: u32,
    pub id: SceneId,
}

impl fmt::Display for SceneName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "scene {} ({})", self.number, self.id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scene {
    pub id: SceneId,
    /// Its place in the session now, from 1.
    pub number: u32,
    /// What the picture shows.
    pub moment: String,
    /// The words to listen for before turning the page.
    pub cue: String,
    /// The page in the paper book.
    pub page: Option<u32>,
    pub subjects: Vec<Slug>,
    /// What is read while the picture is shown, as [`crate::words`] reads it.
    /// Never part of a prompt.
    pub text: Option<String>,
}

impl Scene {
    pub fn name(&self) -> SceneName {
        SceneName {
            number: self.number,
            id: self.id.clone(),
        }
    }
}

/// A scene as someone wrote it. Its place in the list is its number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenScene {
    /// Without one, the scene is recognized by its words: see [`crate::match_scenes`].
    pub id: Option<SceneId>,
    pub moment: String,
    pub cue: String,
    pub page: Option<u32>,
    pub subjects: Vec<Slug>,
    pub text: Option<String>,
}

/// A scene that left the session after pictures were made for it. They are kept,
/// and are its own again if the scene comes back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovedScene {
    pub id: SceneId,
    pub moment: String,
    pub cue: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_are_a_number_and_anything_else_is_an_id() {
        assert_eq!("12".parse(), Ok(SceneRef::Number(12)));
        let id = SceneId::parse("the-2-stones").unwrap();
        assert_eq!("the-2-stones".parse(), Ok(SceneRef::Id(id)));
        for bad in ["", "-1", "Two Stones", "99999999999"] {
            assert!(bad.parse::<SceneRef>().is_err(), "{bad}");
        }
        assert!(SceneId::parse("12").is_err());
    }
}
