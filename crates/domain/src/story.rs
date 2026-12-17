use std::collections::HashSet;

use crate::{
    Audience, Cost, DomainError, PictureName, RemovedScene, Scene, SceneId, SceneRef, Slug,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubjectKind {
    Character,
    Place,
    Thing,
}

/// Anything that must look the same every time it appears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    pub slug: Slug,
    pub name: String,
    pub kind: SubjectKind,
    /// Goes into every prompt word for word.
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Story {
    pub slug: Slug,
    pub title: String,
    /// The one style line that ends every prompt.
    pub style: String,
    pub subjects: Vec<Subject>,
}

impl Story {
    pub fn subject(&self, slug: &Slug) -> Option<&Subject> {
        self.subjects.iter().find(|s| &s.slug == slug)
    }

    /// Takes the newer title, style and descriptions, and keeps subjects that
    /// only earlier sessions mention.
    pub fn merge(mut self, newer: Story) -> Story {
        self.title = newer.title;
        self.style = newer.style;
        for subject in newer.subjects {
            match self.subjects.iter_mut().find(|s| s.slug == subject.slug) {
                Some(old) => *old = subject,
                None => self.subjects.push(subject),
            }
        }
        self
    }

    pub fn check(&self) -> Result<(), DomainError> {
        filled(&self.title, "the story title")?;
        filled(&self.style, "the style line")?;
        let mut seen = HashSet::new();
        for subject in &self.subjects {
            filled(&subject.name, &format!("the name of {}", subject.slug))?;
            filled(
                &subject.description,
                &format!("the description of {}", subject.slug),
            )?;
            if !seen.insert(&subject.slug) {
                return Err(DomainError::Duplicate(format!("subject {}", subject.slug)));
            }
        }
        Ok(())
    }
}

/// One sitting of reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub number: u32,
    /// Fixed once the session has scenes, because they were cut for it.
    pub audience: Audience,
    pub scenes: Vec<Scene>,
    pub removed: Vec<RemovedScene>,
}

impl Session {
    pub fn empty(number: u32) -> Self {
        Self {
            number,
            audience: Audience::default(),
            scenes: Vec::new(),
            removed: Vec::new(),
        }
    }

    pub fn scene(&self, wanted: &SceneRef) -> Option<&Scene> {
        self.scenes.iter().find(|s| match wanted {
            SceneRef::Number(number) => s.number == *number,
            SceneRef::Id(id) => s.id == *id,
        })
    }

    pub fn check(&self, story: &Story) -> Result<(), DomainError> {
        if self.scenes.is_empty() {
            return Err(DomainError::Empty(format!("session {}", self.number)));
        }
        for scene in &self.scenes {
            let n = scene.number;
            filled(&scene.moment, &format!("the moment of scene {n}"))?;
            filled(&scene.cue, &format!("the cue of scene {n}"))?;
            let mut seen = HashSet::new();
            for slug in &scene.subjects {
                if story.subject(slug).is_none() {
                    return Err(DomainError::UnknownSubject {
                        scene: n,
                        subject: slug.clone(),
                    });
                }
                if !seen.insert(slug) {
                    return Err(DomainError::Duplicate(format!("{slug} in scene {n}")));
                }
            }
        }
        Ok(())
    }
}

/// The reference picture a subject is drawn from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub subject: Slug,
    pub file: PictureName,
    pub approved: bool,
}

/// One try at drawing a scene. Tries are added, never replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub scene: SceneId,
    pub number: u32,
    pub file: PictureName,
    pub model: String,
    pub prompt: String,
    pub cost: Cost,
    pub chosen: bool,
}

/// An attempt before the library has numbered it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAttempt {
    pub scene: SceneId,
    pub file: PictureName,
    pub model: String,
    pub prompt: String,
    pub cost: Cost,
}

fn filled(text: &str, what: &str) -> Result<(), DomainError> {
    if text.trim().is_empty() {
        Err(DomainError::Empty(what.to_owned()))
    } else {
        Ok(())
    }
}
