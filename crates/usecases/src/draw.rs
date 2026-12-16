use domain::{Attempt, Cost, NewAttempt, Slug};
use ports::{
    driven::PaintRequest,
    driving::{AppError, AppResult, DrawPlan, DrawScenes, Selection},
};

use crate::UseCases;

impl DrawScenes for UseCases {
    fn plan(&self, story: &Slug, session: u32, selection: Selection) -> AppResult<DrawPlan> {
        let loaded = self.load(story, session)?;
        let scenes: Vec<u32> = match selection {
            Selection::Scene(n) => vec![loaded.scene(n)?.number],
            Selection::Missing => {
                let numbers = loaded.session.scenes.iter().map(|s| s.number);
                numbers.filter(|&n| loaded.chosen(n).is_none()).collect()
            }
        };
        let mut cost = Cost::ZERO;
        for &number in &scenes {
            let (cast, _) = loaded.ready(number)?;
            let sheets = cast.iter().filter(|m| m.sheet.is_some()).count();
            cost = cost + self.painter.estimate(sheets);
        }
        if !scenes.is_empty() {
            self.painter.ready()?;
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
        let loaded = self.load(story, session)?;
        let (cast, prompt) = loaded.ready(scene)?;
        let mut sheets = Vec::new();
        for sheet in cast.iter().filter_map(|m| m.sheet) {
            sheets.push(self.pictures.load(&sheet.file)?);
        }
        let request = PaintRequest { prompt, sheets };
        let painting = self.painter.paint(&request)?;
        // The file first: a crash may leave a stray file, never a record without one.
        let file = self.pictures.save(
            &format!("{story}/s{session:02}/scene-{scene:02}"),
            &painting.image,
        )?;
        let attempt = NewAttempt {
            scene,
            file,
            model: self.painter.model().to_owned(),
            prompt: request.prompt,
            cost: painting.cost,
        };
        Ok(self.library.add_attempt(story, session, attempt)?)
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
