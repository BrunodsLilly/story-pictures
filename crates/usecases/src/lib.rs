//! Implements the driving ports by calling the driven ones.

mod booklet;
mod draw;
mod import;
mod key;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use domain::{Attempt, CastMember, Session, Sheet, Slug, Story};
use ports::{
    driven::{BookletRenderer, KeyStore, Library, Painter, PictureStore},
    driving::{AppError, AppResult},
};

pub struct UseCases {
    pub library: Arc<dyn Library>,
    pub pictures: Arc<dyn PictureStore>,
    pub painter: Arc<dyn Painter>,
    pub renderer: Arc<dyn BookletRenderer>,
    pub keys: Arc<dyn KeyStore>,
}

/// Everything saved about one session.
struct Loaded {
    story: Story,
    session: Session,
    sheets: Vec<Sheet>,
    attempts: Vec<Attempt>,
}

impl Loaded {
    fn chosen(&self, scene: u32) -> Option<&Attempt> {
        self.attempts.iter().find(|a| a.scene == scene && a.chosen)
    }

    fn scene(&self, number: u32) -> AppResult<&domain::Scene> {
        self.session
            .scene(number)
            .ok_or_else(|| AppError::NotFound(format!("scene {number}")))
    }

    /// The scene's cast and prompt, or the rule that stops it being drawn.
    fn ready(&self, number: u32) -> AppResult<(Vec<CastMember<'_>>, String)> {
        let scene = self.scene(number)?;
        let cast = domain::cast(&self.story, scene, &self.sheets)?;
        let prompt = prompts::scene_prompt(&self.story, scene, &cast);
        Ok((cast, prompt))
    }

    /// Scenes whose chosen picture was drawn from different words.
    fn outdated(&self) -> Vec<u32> {
        let numbers = self.session.scenes.iter().map(|s| s.number);
        numbers
            .filter(|&n| {
                self.chosen(n)
                    .is_some_and(|a| self.ready(n).map_or(true, |(_, p)| p != a.prompt))
            })
            .collect()
    }
}

impl UseCases {
    fn load(&self, story: &Slug, session: u32) -> AppResult<Loaded> {
        Ok(Loaded {
            story: self
                .library
                .story(story)?
                .ok_or_else(|| AppError::NotFound(format!("story called {story}")))?,
            session: self
                .library
                .session(story, session)?
                .ok_or_else(|| AppError::NotFound(format!("session {session} in {story}")))?,
            sheets: self.library.sheets(story)?,
            attempts: self.library.attempts(story, session)?,
        })
    }
}
