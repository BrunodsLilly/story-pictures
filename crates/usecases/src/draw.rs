use domain::{Attempt, Cost, Slug};
use ports::{
    driven::PaintRequest,
    driving::{AppError, AppResult, DrawPlan, DrawScenes, Selection},
};

use crate::{Made, UseCases};

impl DrawScenes for UseCases {
    fn plan(&self, story: &Slug, session: u32, selection: Selection) -> AppResult<DrawPlan> {
        let painter = self.painter()?;
        let loaded = self.load(story, session)?;
        let scenes = loaded.select(selection)?;
        let mut cost = Cost::ZERO;
        for &number in &scenes {
            let (cast, _) = loaded.ready(number)?;
            let sheets = cast.iter().filter(|m| m.sheet.is_some()).count();
            cost = cost + painter.estimate(sheets);
        }
        if !scenes.is_empty() {
            painter.ready()?;
        }
        let mut outdated = loaded.outdated();
        outdated.retain(|n| !scenes.contains(n));
        Ok(DrawPlan {
            scenes,
            cost,
            outdated,
        })
    }

    fn draw(&self, story: &Slug, session: u32, scene: u32) -> AppResult<Attempt> {
        let painter = self.painter()?;
        let loaded = self.load(story, session)?;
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

    fn choose(&self, story: &Slug, session: u32, scene: u32, attempt: u32) -> AppResult<()> {
        if self.library.choose(story, session, scene, attempt)? {
            Ok(())
        } else {
            Err(AppError::NotFound(format!(
                "attempt {attempt} at scene {scene} in {story}, session {session}"
            )))
        }
    }
}
