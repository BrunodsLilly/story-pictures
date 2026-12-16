use domain::{Cost, SceneName, SceneRef, Slug};
use ports::{
    driven::PaintRequest,
    driving::{AppError, AppResult, DrawPlan, DrawScenes, NewPicture, Selection},
};

use crate::{Made, UseCases};

impl DrawScenes for UseCases {
    fn plan(&self, story: &Slug, session: u32, selection: Selection) -> AppResult<DrawPlan> {
        let painter = self.painter()?;
        let loaded = self.load(story, session)?;
        let scenes = loaded.select(&selection)?;
        let mut cost = Cost::ZERO;
        for scene in &scenes {
            let (cast, _) = loaded.ready(scene)?;
            let sheets = cast.iter().filter(|m| m.sheet.is_some()).count();
            cost = cost + painter.estimate(sheets);
        }
        if !scenes.is_empty() {
            painter.ready()?;
        }
        let mut outdated = loaded.outdated();
        outdated.retain(|name| scenes.iter().all(|s| s.id != name.id));
        Ok(DrawPlan {
            scenes: scenes.into_iter().map(|s| s.name()).collect(),
            cost,
            outdated,
        })
    }

    fn draw(&self, story: &Slug, session: u32, scene: &SceneRef) -> AppResult<NewPicture> {
        let painter = self.painter()?;
        let loaded = self.load(story, session)?;
        let scene = loaded.scene(scene)?;
        let (cast, prompt) = loaded.ready(scene)?;
        let mut sheets = Vec::new();
        for sheet in cast.iter().filter_map(|m| m.sheet) {
            // Only the copy that is sent gets smaller. The saved sheet, and its
            // approval, stay as they are.
            let saved = self.pictures.load(&sheet.file)?;
            let smaller = self
                .shrinker
                .shrink(&saved, painter.sheet_limit())
                .map_err(|cause| AppError::UnusableSheet {
                    subject: sheet.subject.clone(),
                    cause,
                })?;
            sheets.push(smaller.unwrap_or(saved));
        }
        let request = PaintRequest { prompt, sheets };
        let painting = painter.paint(&request)?;
        let made = Made {
            by: painter.model(),
            prompt: request.prompt,
            cost: painting.cost,
        };
        self.add_picture(story, session, scene, &painting.image, made)
    }

    fn choose(
        &self,
        story: &Slug,
        session: u32,
        scene: &SceneRef,
        attempt: u32,
    ) -> AppResult<SceneName> {
        let scene = self.load(story, session)?.scene(scene)?.name();
        if self.library.choose(story, session, &scene.id, attempt)? {
            Ok(scene)
        } else {
            Err(AppError::NotFound(format!(
                "attempt {attempt} at {scene} in {story}, session {session}"
            )))
        }
    }
}
