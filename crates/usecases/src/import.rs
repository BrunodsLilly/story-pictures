use std::collections::HashSet;

use domain::{Scene, Session, Sheet, Slug};
use person::ApproveSheets;
use ports::driving::{AppError, AppResult, Draft, ImportStory, Imported};

use crate::UseCases;

impl ImportStory for UseCases {
    fn import(&self, draft: Draft) -> AppResult<Imported> {
        // Checked on its own first, so a mistake in the file is not hidden by the merge.
        draft.story.check()?;
        let slug = draft.story.slug.clone();
        let story = match self.library.story(&slug)? {
            Some(saved) => saved.merge(draft.story),
            None => draft.story,
        };
        let saved = self
            .library
            .session(&slug, draft.session)?
            .unwrap_or_else(|| Session::empty(draft.session));
        let attempts = self.library.attempts(&slug, draft.session)?;
        let pictured: HashSet<_> = attempts.into_iter().map(|a| a.scene).collect();
        let matched = domain::match_scenes(&saved, &pictured, draft.scenes)?;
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
            let file = self
                .pictures
                .save(&format!("{slug}/sheets/{subject}"), &image)?;
            self.library.save_sheet(
                &slug,
                &Sheet {
                    subject,
                    file,
                    approved: false,
                },
            )?;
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

impl ApproveSheets for UseCases {
    fn approve(&self, story: &Slug, subject: &Slug) -> AppResult<()> {
        let mut sheet = self
            .library
            .sheets(story)?
            .into_iter()
            .find(|s| &s.subject == subject)
            .ok_or_else(|| AppError::NotFound(format!("sheet for {subject} in {story}")))?;
        sheet.approved = true;
        Ok(self.library.save_sheet(story, &sheet)?)
    }
}
