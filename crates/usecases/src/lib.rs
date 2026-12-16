//! Implements the driving ports by calling the driven ones.

mod booklet;
mod by_hand;
mod draw;
mod import;
mod key;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use domain::{Attempt, CastMember, Cost, Image, NewAttempt, Session, Sheet, Slug, Story};
use ports::{
    driven::{BookletRenderer, KeyStore, Library, Painter, PictureStore, Shrinker},
    driving::{AppError, AppResult, Selection},
};

pub struct UseCases {
    pub library: Arc<dyn Library>,
    pub pictures: Arc<dyn PictureStore>,
    pub shrinker: Arc<dyn Shrinker>,
    /// None when the user did not say who draws. Then nothing can be spent.
    pub painter: Option<Arc<dyn Painter>>,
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

    fn select(&self, selection: Selection) -> AppResult<Vec<u32>> {
        Ok(match selection {
            Selection::Scene(n) => vec![self.scene(n)?.number],
            Selection::Missing => {
                let numbers = self.session.scenes.iter().map(|s| s.number);
                numbers.filter(|&n| self.chosen(n).is_none()).collect()
            }
        })
    }

    /// The scene's cast and prompt, or the rule that stops it being drawn.
    fn ready(&self, number: u32) -> AppResult<(Vec<CastMember<'_>>, String)> {
        let scene = self.scene(number)?;
        let cast = domain::cast(&self.story, scene, &self.sheets)?;
        let prompt = prompts::scene_prompt(&self.story, scene, &cast);
        Ok((cast, prompt))
    }

    /// Scenes whose chosen picture was drawn from different words of the user's.
    /// A change to our own wording does not count.
    fn outdated(&self) -> Vec<u32> {
        let numbers = self.session.scenes.iter().map(|s| s.number);
        numbers
            .filter(|&n| self.chosen(n).is_some_and(|a| !self.is_current(a)))
            .collect()
    }

    fn is_current(&self, attempt: &Attempt) -> bool {
        self.session.scene(attempt.scene).is_some_and(|scene| {
            domain::cast(&self.story, scene, &self.sheets)
                .is_ok_and(|cast| prompts::same_words(&attempt.prompt, &self.story, scene, &cast))
        })
    }
}

/// How a picture came to be.
struct Made<'a> {
    by: &'a str,
    prompt: String,
    cost: Cost,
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

    fn painter(&self) -> AppResult<&dyn Painter> {
        self.painter.as_deref().ok_or(AppError::NoPainter)
    }

    /// Saves a finished picture as the scene's newest attempt, and chooses it.
    fn add_picture(
        &self,
        story: &Slug,
        session: u32,
        scene: u32,
        image: &Image,
        made: Made<'_>,
    ) -> AppResult<Attempt> {
        // The file first: a crash may leave a stray file, never a record without one.
        let hint = format!("{story}/s{session:02}/scene-{scene:02}");
        let file = self.pictures.save(&hint, image)?;
        let attempt = NewAttempt {
            scene,
            file,
            model: made.by.to_owned(),
            prompt: made.prompt,
            cost: made.cost,
        };
        Ok(self.library.add_attempt(story, session, attempt)?)
    }
}
