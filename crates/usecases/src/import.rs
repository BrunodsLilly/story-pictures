use std::collections::HashSet;

use domain::{Matched, Scene, Session, Slug, WrittenScene};
use ports::driving::{AppError, AppResult, Draft, ImportStory, Imported};

use crate::UseCases;

impl UseCases {
    /// Finds each scene among the saved ones. Saves nothing.
    pub(crate) fn matched(
        &self,
        story: &Slug,
        session: u32,
        scenes: Vec<WrittenScene>,
    ) -> AppResult<Matched> {
        let saved = self.library.session(story, session)?;
        let saved = saved.unwrap_or_else(|| Session::empty(session));
        let attempts = self.library.attempts(story, session)?;
        let pictured: HashSet<_> = attempts.into_iter().map(|a| a.scene).collect();
        Ok(domain::match_scenes(&saved, &pictured, scenes)?)
    }
}

impl ImportStory for UseCases {
    fn import(&self, draft: Draft) -> AppResult<Imported> {
        // Checked on its own first, so a mistake in the file is not hidden by the merge.
        draft.story.check()?;
        let slug = draft.story.slug.clone();
        let story = match self.library.story(&slug)? {
            Some(saved) => saved.merge(draft.story),
            None => draft.story,
        };
        let matched = self.matched(&slug, draft.session, draft.scenes)?;
        matched.session.check(&story)?;
        for (subject, _) in &draft.sheets {
            if story.subject(subject).is_none() {
                return Err(AppError::NotFound(format!("subject called {subject}")));
            }
        }

        self.library.save_story(&story)?;
        self.library
            .save_session(&slug, &matched.session, &matched.renamed)?;
        let saved = self.library.sheets(&slug)?;
        for (subject, image) in draft.sheets {
            let current = saved.iter().find(|s| s.subject == subject);
            // The same picture again keeps its approval.
            if let Some(sheet) = current
                && self.pictures.load(&sheet.file).is_ok_and(|i| i == image)
            {
                continue;
            }
            self.add_sheet(&slug, &subject, &image)?;
        }
        let sheets = self.library.sheets(&slug)?;
        let unapproved = sheets.into_iter().filter(|s| !s.approved);
        Ok(Imported {
            scenes: matched.session.scenes.iter().map(Scene::name).collect(),
            added: matched.added,
            removed: matched.removed,
            unapproved: unapproved.map(|s| s.subject).collect(),
        })
    }
}
