//! Implements the driving ports by calling the driven ones.

mod booklet;
mod by_hand;
mod draw;
mod import;
mod key;
mod plan;
mod quotes;
mod scenes;
mod sheets;
mod site;
#[cfg(test)]
mod tests;
mod thinking;

use std::sync::Arc;

use domain::{
    Attempt, CastMember, Cost, Image, NewAttempt, Scene, SceneName, SceneRef, Session, Sheet, Slug,
    Story,
};
use ports::{
    driven::{BookletRenderer, KeyStore, Library, Painter, PictureStore, Shrinker, Thinker},
    driving::{AppError, AppResult, NewPicture, Selection},
};

pub use quotes::Quotes;
pub use site::SiteMaker;
pub use thinking::Budgets;

pub struct UseCases {
    pub library: Arc<dyn Library>,
    pub pictures: Arc<dyn PictureStore>,
    pub shrinker: Arc<dyn Shrinker>,
    /// None when the user did not say who draws. Then nothing can be spent.
    pub painter: Option<Arc<dyn Painter>>,
    /// None when the user did not say who thinks. Nothing but the agent needs one.
    pub thinker: Option<Arc<dyn Thinker>>,
    pub renderer: Arc<dyn BookletRenderer>,
    pub keys: Arc<dyn KeyStore>,
    pub quotes: Quotes,
    pub budgets: Budgets,
}

/// Everything saved about one session.
struct Loaded {
    story: Story,
    session: Session,
    sheets: Vec<Sheet>,
    attempts: Vec<Attempt>,
}

impl Loaded {
    fn attempts_at<'a>(&'a self, scene: &'a Scene) -> impl Iterator<Item = &'a Attempt> {
        self.attempts.iter().filter(|a| a.scene == scene.id)
    }

    fn chosen(&self, scene: &Scene) -> Option<&Attempt> {
        self.attempts
            .iter()
            .find(|a| a.scene == scene.id && a.chosen)
    }

    fn scene(&self, wanted: &SceneRef) -> AppResult<&Scene> {
        self.session
            .scene(wanted)
            .ok_or_else(|| AppError::NotFound(wanted.to_string()))
    }

    fn select(&self, selection: &Selection) -> AppResult<Vec<&Scene>> {
        Ok(match selection {
            Selection::Scene(wanted) => vec![self.scene(wanted)?],
            Selection::Missing => {
                let scenes = self.session.scenes.iter();
                scenes.filter(|s| self.chosen(s).is_none()).collect()
            }
            Selection::These(wanted) => {
                for id in wanted {
                    self.scene(&SceneRef::Id(id.clone()))?;
                }
                let scenes = self.session.scenes.iter();
                scenes.filter(|s| wanted.contains(&s.id)).collect()
            }
        })
    }

    /// The scene's cast and prompt, or the rule that stops it being drawn.
    fn ready(&self, scene: &Scene) -> AppResult<(Vec<CastMember<'_>>, String)> {
        let cast = domain::cast(&self.story, scene, &self.sheets)?;
        let prompt = prompts::scene_prompt(&self.story, scene, &cast);
        Ok((cast, prompt))
    }

    fn outdated(&self) -> Vec<SceneName> {
        let scenes = self.session.scenes.iter();
        scenes
            .filter(|s| self.is_outdated(s))
            .map(Scene::name)
            .collect()
    }

    /// Whether the chosen picture was drawn from different words of the user's.
    /// A change to our own wording does not count.
    fn is_outdated(&self, scene: &Scene) -> bool {
        self.chosen(scene).is_some_and(|attempt| {
            !domain::cast(&self.story, scene, &self.sheets)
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
            story: self.story(story)?,
            session: self
                .library
                .session(story, session)?
                .ok_or_else(|| AppError::NotFound(format!("session {session} in {story}")))?,
            sheets: self.library.sheets(story)?,
            attempts: self.library.attempts(story, session)?,
        })
    }

    fn story(&self, story: &Slug) -> AppResult<Story> {
        let found = self.library.story(story)?;
        found.ok_or_else(|| AppError::NotFound(format!("story called {story}")))
    }

    fn painter(&self) -> AppResult<&dyn Painter> {
        self.painter.as_deref().ok_or(AppError::NoPainter)
    }

    /// Saves a finished picture as the scene's newest attempt, and chooses it.
    fn add_picture(
        &self,
        story: &Slug,
        session: u32,
        scene: &Scene,
        image: &Image,
        made: Made<'_>,
    ) -> AppResult<NewPicture> {
        // The file first: a crash may leave a stray file, never a record without one.
        let hint = format!("{story}/s{session:02}/{}", scene.id);
        let file = self.pictures.save(&hint, image)?;
        let attempt = NewAttempt {
            scene: scene.id.clone(),
            file,
            model: made.by.to_owned(),
            prompt: made.prompt,
            cost: made.cost,
        };
        Ok(NewPicture {
            scene: scene.name(),
            attempt: self.library.add_attempt(story, session, attempt)?,
        })
    }
}
