use domain::{
    DomainError, Manuscript, Page, PlannedScene, Scene, Sheet, Slug, Span, Story, WrittenScene,
    count_words, far_off, one_line,
};
use ports::driving::{
    AppError, AppResult, Book, BookOrder, BookText, Look, PlacedScene, PlanBook, RunId,
};

use crate::{UseCases, draw::takes};

const MOST_PACE: u32 = 500;
/// More would not fit in one answer of a language model.
const MOST_PICTURES: u32 = 200;
const MOST_SUBJECTS: usize = 30;

/// The most letters each may have. A picture prompt holds several of them.
const NAME: usize = 100;
const STYLE: usize = 500;
const DESCRIPTION: usize = 800;
const MOMENT: usize = 600;

fn manuscript(text: &BookText) -> AppResult<Manuscript> {
    let (pace, usual) = (text.pace, text.audience.pace());
    if !(usual.least..=MOST_PACE).contains(&pace) {
        return Err(AppError::Rule(DomainError::BadPace {
            pace,
            least: usual.least,
            most: MOST_PACE,
        }));
    }
    let manuscript = if usual.by_line {
        Manuscript::by_line(&text.text)?
    } else {
        Manuscript::new(&text.text)?
    };
    let words = count_words(&text.text);
    if words > (pace * MOST_PICTURES) as usize {
        return Err(AppError::Rule(DomainError::TooManyPictures {
            words,
            pace,
            most: MOST_PICTURES,
        }));
    }
    Ok(manuscript)
}

/// The scenes with where their words are. None if they are not of this text.
fn placed(manuscript: &Manuscript, scenes: &[Scene], pace: u32) -> Option<Vec<PlacedScene>> {
    let spans = manuscript.spans(scenes)?;
    let last = manuscript.last();
    let pages = manuscript.pages(pace);
    let placed = scenes.iter().zip(spans).map(|(scene, span)| {
        let words = count_words(scene.text.as_deref().unwrap_or_default());
        // A long sentence cannot be cut, and what is left at the end can be short.
        let no_choice = if words > pace as usize {
            span.first == span.last
        } else {
            span.last == last
        };
        PlacedScene {
            scene: scene.clone(),
            span,
            words,
            far_off: far_off(words, pace) && !no_choice && !is_page(&pages, span),
        }
    });
    Some(placed.collect())
}

/// Whether these words are just what the author put on one short page.
fn is_page(pages: &[Page], span: Span) -> bool {
    pages.iter().any(|page| page.whole && page.span == span)
}

impl UseCases {
    fn placed(&self, text: &BookText, manuscript: &Manuscript) -> AppResult<Vec<PlacedScene>> {
        let Some(session) = self.library.session(&text.story, text.session)? else {
            return Ok(Vec::new());
        };
        if session.scenes.is_empty() {
            return Ok(Vec::new());
        }
        // First, because the pieces of another audience may end elsewhere.
        if session.audience != text.audience {
            return Err(AppError::OtherAudience {
                story: text.story.clone(),
                session: text.session,
                saved: session.audience,
                wanted: text.audience,
            });
        }
        placed(manuscript, &session.scenes, text.pace).ok_or_else(|| AppError::OtherWords {
            story: text.story.clone(),
            session: text.session,
        })
    }
}

/// The new words on one line. If they are the saved ones, those stay to the letter,
/// with the line breaks and the length that a story file may have given them.
fn words(new: &str, saved: Option<&str>, what: &str, most: usize) -> AppResult<String> {
    let line = |text: &str| one_line(text, what, usize::MAX);
    match saved {
        Some(saved) if line(saved) == line(new) => Ok(saved.to_owned()),
        _ => Ok(one_line(new, what, most)?),
    }
}

/// The story with the new look. What the look leaves out stays as it is saved.
fn story_with(look: Look, slug: &Slug, saved: Option<&Story>) -> AppResult<Story> {
    if look.subjects.len() > MOST_SUBJECTS {
        return Err(AppError::Rule(DomainError::TooManySubjects {
            count: look.subjects.len(),
            most: MOST_SUBJECTS,
        }));
    }
    let shared = |new: Option<String>, saved: Option<&str>, what: &str, most: usize| {
        let new = new.as_deref().or(saved).unwrap_or_default();
        words(new, saved, what, most)
    };
    let title = saved.map(|s| s.title.as_str());
    let style = saved.map(|s| s.style.as_str());
    let mut new = Story {
        slug: slug.clone(),
        title: shared(look.title, title, "the story title", NAME)?,
        style: shared(look.style, style, "the style line", STYLE)?,
        subjects: look.subjects,
    };
    for subject in &mut new.subjects {
        let slug = &subject.slug;
        let saved = saved.and_then(|s| s.subject(slug));
        let what = format!("the name of {slug}");
        let name = saved.map(|s| s.name.as_str());
        subject.name = words(&subject.name, name, &what, NAME)?;
        let what = format!("the description of {slug}");
        let description = saved.map(|s| s.description.as_str());
        subject.description = words(&subject.description, description, &what, DESCRIPTION)?;
    }
    new.check()?;
    Ok(match saved {
        Some(saved) => saved.clone().merge(new),
        None => new,
    })
}

/// Puts the new scenes among the saved ones, whose own words stay as they are.
fn join(
    manuscript: &Manuscript,
    pages: &[Page],
    saved: Vec<PlacedScene>,
    mut new: Vec<PlannedScene>,
) -> AppResult<Vec<WrittenScene>> {
    // Many pages of a very short text end with the same words, so a cue does not
    // tell which scene this is. The page it stands on does.
    for old in saved.iter().filter(|s| is_page(pages, s.span)) {
        let id = Some(old.scene.id.clone());
        if new.iter().all(|s| s.id != id)
            && let Some(scene) = new.iter_mut().find(|s| s.span == old.span)
        {
            scene.id = scene.id.take().or(id);
        }
    }
    let first = new.iter().map(|s| s.span.first).min();
    let last = new.iter().map(|s| s.span.last).max();
    let (Some(first), Some(last)) = (first, last) else {
        return Err(AppError::Rule(DomainError::Empty(
            "the list of scenes".into(),
        )));
    };
    let (before, rest): (Vec<_>, Vec<_>) = saved.into_iter().partition(|s| s.span.last < first);
    let after: Vec<_> = rest.into_iter().filter(|s| s.span.first > last).collect();
    let whole = manuscript.whole();
    let part = Span {
        first: before.last().map_or(whole.first, |s| s.span.last + 1),
        last: after.first().map_or(whole.last, |s| s.span.first - 1),
    };
    let number = before.last().map_or(0, |s| s.scene.number) + 1;
    let filled = manuscript.fill(part, number, new)?;
    let kept = |placed: Vec<PlacedScene>| {
        placed
            .into_iter()
            .map(|PlacedScene { scene, .. }| WrittenScene {
                id: Some(scene.id),
                moment: scene.moment,
                cue: scene.cue,
                page: scene.page,
                subjects: scene.subjects,
                text: scene.text,
            })
    };
    Ok(kept(before).chain(filled).chain(kept(after)).collect())
}

impl PlanBook for UseCases {
    fn text(&self, order: BookOrder) -> AppResult<BookText> {
        let saved = |session| self.library.session(&order.story, session);
        let audience = match order.audience {
            Some(named) => named,
            None => match saved(order.session)? {
                Some(session) => session.audience,
                None => saved(order.session.saturating_sub(1))?
                    .map(|before| before.audience)
                    .unwrap_or_default(),
            },
        };
        Ok(BookText {
            story: order.story,
            session: order.session,
            text: order.text,
            audience,
            pace: order.pace.unwrap_or(audience.pace().usual),
        })
    }

    fn book(&self, text: &BookText) -> AppResult<Book> {
        let manuscript = manuscript(text)?;
        Ok(Book {
            pieces: manuscript.pieces().map(str::to_owned).collect(),
            pages: manuscript.pages(text.pace),
            words: count_words(&text.text),
            story: self.library.story(&text.story)?,
            scenes: self.placed(text, &manuscript)?,
        })
    }

    fn asked(&self, run: &RunId) -> bool {
        self.budgets.may_change(run)
    }

    fn set_look(&self, run: &RunId, text: &BookText, look: Look) -> AppResult<Vec<Slug>> {
        // Never touches a story that this text is not a part of.
        self.placed(text, &manuscript(text)?)?;
        let saved = self.library.story(&text.story)?;
        let story = story_with(look, &text.story, saved.as_ref())?;
        let drawn_from = |story: &Story, slug: &Slug| {
            let subject = story.subject(slug)?;
            Some(prompts::sheet_prompt(story, subject))
        };
        let mut unfit = self.library.sheets(&text.story)?;
        unfit.retain(|sheet| {
            let before = saved.as_ref().and_then(|s| drawn_from(s, &sheet.subject));
            before != drawn_from(&story, &sheet.subject)
        });
        // This knows that the person spoke, not what they said. So after any words of
        // theirs a model can change more than they asked for. Then the approval goes,
        // and they see the new look and a price before anything is drawn.
        if unfit.iter().any(|sheet| sheet.approved) && !self.asked(run) {
            let before = |slug: &Slug| saved.as_ref().and_then(|s| s.subject(slug));
            unfit.retain(|s| s.approved && before(&s.subject) != story.subject(&s.subject));
            return Err(AppError::LookApproved {
                style: saved.is_some_and(|s| s.style != story.style),
                subjects: unfit.into_iter().map(|s| s.subject).collect(),
            });
        }
        // The approval goes first: a crash must not leave one for another look.
        for sheet in &unfit {
            let sheet = Sheet {
                approved: false,
                ..sheet.clone()
            };
            self.library.save_sheet(&text.story, &sheet)?;
        }
        self.library.save_story(&story)?;
        Ok(unfit.into_iter().map(|s| s.subject).collect())
    }

    fn set_scenes(&self, text: &BookText, mut scenes: Vec<PlannedScene>) -> AppResult<Book> {
        let manuscript = manuscript(text)?;
        let saved = self.placed(text, &manuscript)?;
        for scene in &mut scenes {
            scene.moment = one_line(&scene.moment, "the moment of a scene", MOMENT)?;
        }
        let pages = manuscript.pages(text.pace);
        let scenes = join(&manuscript, &pages, saved, scenes)?;
        let story = self.story(&text.story)?;
        let mut matched = self.matched(&text.story, text.session, scenes)?;
        matched.session.audience = text.audience;
        matched.session.check(&story)?;
        for scene in &matched.session.scenes {
            domain::fits(&story, scene)?;
            // Now, and not only when drawing: by then the sheets are paid for.
            if let Some(painter) = &self.painter {
                takes(painter.as_ref(), scene, scene.subjects.len())?;
            }
        }
        self.library
            .save_session(&text.story, &matched.session, &matched.renamed)?;
        self.book(text)
    }
}
