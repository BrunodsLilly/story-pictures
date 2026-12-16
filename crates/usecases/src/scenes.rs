use domain::Slug;
use ports::driving::{AppResult, SceneState, SessionState, ShowScenes};

use crate::UseCases;

impl ShowScenes for UseCases {
    fn scenes(&self, story: &Slug, session: u32) -> AppResult<SessionState> {
        let loaded = self.load(story, session)?;
        let scenes = loaded.session.scenes.iter().map(|scene| SceneState {
            scene: scene.clone(),
            attempts: loaded.attempts_at(scene).cloned().collect(),
            outdated: loaded.is_outdated(scene),
        });
        Ok(SessionState {
            scenes: scenes.collect(),
            title: loaded.story.title,
            removed: loaded.session.removed,
        })
    }
}
