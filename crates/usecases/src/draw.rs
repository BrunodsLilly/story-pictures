use domain::{Cost, Scene, SceneId, SceneName, SceneRef, Slug};
use person::AcceptCost;
use ports::{
    driven::{PaintRequest, Painter},
    driving::{AppError, AppResult, DrawPlan, DrawScenes, NewPicture, QuoteId, Selection},
};

use crate::{
    Loaded, Made, UseCases,
    quotes::{Job, Work},
};

impl AcceptCost for UseCases {
    fn accept_cost(&self, quote: &QuoteId, cost: Cost) -> AppResult<()> {
        self.quotes.accept(quote, cost)
    }
}

/// Not every painter takes as many sheets as a scene may have.
pub fn takes(painter: &dyn Painter, scene: &Scene, sheets: usize) -> AppResult<()> {
    let most = painter.most_sheets();
    if sheets > most {
        return Err(AppError::TooManySheets {
            scene: scene.number,
            count: sheets,
            most,
        });
    }
    Ok(())
}

/// What drawing the scene would send now, and its price.
fn job(loaded: &Loaded, scene: &Scene, painter: &dyn Painter) -> AppResult<Job> {
    let (cast, prompt) = loaded.ready(scene)?;
    let sheets: Vec<_> = cast
        .iter()
        .filter_map(|m| m.sheet)
        .map(|s| (s.subject.clone(), s.file.clone()))
        .collect();
    takes(painter, scene, sheets.len())?;
    Ok(Job {
        story: loaded.story.slug.clone(),
        work: Work::Scene {
            session: loaded.session.number,
            id: scene.id.clone(),
        },
        model: painter.model().to_owned(),
        prompt,
        cost: painter.estimate(sheets.len()),
        sheets,
    })
}

impl DrawScenes for UseCases {
    fn plan(&self, story: &Slug, session: u32, selection: Selection) -> AppResult<DrawPlan> {
        let painter = self.painter()?;
        let loaded = self.load(story, session)?;
        let scenes = loaded.select(&selection)?;
        let jobs = scenes.iter().map(|scene| job(&loaded, scene, painter));
        let jobs = jobs.collect::<AppResult<Vec<_>>>()?;
        if !scenes.is_empty() {
            painter.ready()?;
        }
        let mut outdated = loaded.outdated();
        outdated.retain(|name| scenes.iter().all(|s| s.id != name.id));
        Ok(DrawPlan {
            scenes: scenes.into_iter().map(Scene::name).collect(),
            cost: jobs.iter().map(|j| j.cost).sum(),
            quote: self.quotes.add(jobs),
            outdated,
        })
    }

    fn draw(&self, quote: &QuoteId, scene: &SceneId) -> AppResult<NewPicture> {
        let painter = self.painter()?;
        let accepted = self.quotes.accepted(
            quote,
            |work| matches!(work, Work::Scene { id, .. } if id == scene),
        )?;
        let Work::Scene { session, .. } = accepted.work else {
            return Err(AppError::NotQuoted);
        };
        let loaded = self.load(&accepted.story, session)?;
        // Also when the scene is gone or a rule now stops it: a new plan says why.
        let scene = loaded
            .scene(&SceneRef::Id(scene.clone()))
            .ok()
            .filter(|s| job(&loaded, s, painter).is_ok_and(|now| now == accepted))
            .ok_or_else(|| AppError::QuoteOutOfDate(scene.clone()))?;
        let mut sheets = Vec::new();
        for (subject, file) in &accepted.sheets {
            // Only the copy that is sent gets smaller. The saved sheet, and its
            // approval, stay as they are.
            let saved = self.pictures.load(file)?;
            let smaller = self
                .shrinker
                .shrink(&saved, painter.sheet_limit())
                .map_err(|cause| AppError::UnusableSheet {
                    subject: subject.clone(),
                    cause,
                })?;
            sheets.push(smaller.unwrap_or(saved));
        }
        let request = PaintRequest {
            prompt: accepted.prompt,
            sheets,
        };
        // Before sending, because a request that fails may still be charged.
        self.quotes.use_up(quote, &accepted.work)?;
        let painting = painter.paint(&request)?;
        let made = Made {
            by: painter.model(),
            prompt: request.prompt,
            cost: painting.cost,
        };
        self.add_picture(&accepted.story, session, scene, &painting.image, made)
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
