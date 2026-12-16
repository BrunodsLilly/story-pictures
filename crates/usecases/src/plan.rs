use domain::{
    DomainError, Manuscript, PlannedScene, Scene, Sheet, Slug, Span, Story, WrittenScene,
    count_words, far_off, one_line,
};
use ports::driving::{AppError, AppResult, Book, BookText, Look, PlacedScene, PlanBook};

use crate::UseCases;

const LEAST_PACE: u32 = 10;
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
    let pace = text.pace;
    if !(LEAST_PACE..=MOST_PACE).contains(&pace) {
        return Err(AppError::Rule(DomainError::BadPace {
            pace,
            least: LEAST_PACE,
            most: MOST_PACE,
        }));
    }
    let manuscript = Manuscript::new(&text.text)?;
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
            far_off: far_off(words, pace) && !no_choice,
        }
    });
    Some(placed.collect())
}

impl UseCases {
    fn placed(&self, text: &BookText, manuscript: &Manuscript) -> AppResult<Vec<PlacedScene>> {
        let Some(session) = self.library.session(&text.story, text.session)? else {
            return Ok(Vec::new());
        };
        if session.scenes.is_empty() {
            return Ok(Vec::new());
        }
        placed(manuscript, &session.scenes, text.pace).ok_or_else(|| AppError::OtherWords {
            story: text.story.clone(),
            session: text.session,
        })
    }
}

fn tidy(mut look: Look) -> AppResult<Look> {
    if look.subjects.len() > MOST_SUBJECTS {
        return Err(AppError::Rule(DomainError::TooManySubjects {
            count: look.subjects.len(),
            most: MOST_SUBJECTS,
        }));
    }
    look.title = one_line(&look.title, "the story title", NAME)?;
    look.style = one_line(&look.style, "the style line", STYLE)?;
    for subject in &mut look.subjects {
        let slug = &subject.slug;
        subject.name = one_line(&subject.name, &format!("the name of {slug}"), NAME)?;
        let what = format!("the description of {slug}");
        subject.description = one_line(&subject.description, &what, DESCRIPTION)?;
    }
    Ok(look)
}

/// Puts the new scenes among the saved ones, whose own words stay as they are.
fn join(
    manuscript: &Manuscript,
    saved: Vec<PlacedScene>,
    new: Vec<PlannedScene>,
) -> AppResult<Vec<WrittenScene>> {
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
    fn book(&self, text: &BookText) -> AppResult<Book> {
        let manuscript = manuscript(text)?;
        Ok(Book {
            pieces: manuscript.pieces().map(str::to_owned).collect(),
            words: count_words(&text.text),
            story: self.library.story(&text.story)?,
            scenes: self.placed(text, &manuscript)?,
        })
    }

    fn set_look(&self, text: &BookText, look: Look) -> AppResult<Vec<Slug>> {
        // Never touches a story that this text is not a part of.
        self.placed(text, &manuscript(text)?)?;
        let look = tidy(look)?;
        let new = Story {
            slug: text.story.clone(),
            title: look.title,
            style: look.style,
            subjects: look.subjects,
        };
        new.check()?;
        let saved = self.library.story(&text.story)?;
        let story = match saved.clone() {
            Some(saved) => saved.merge(new),
            None => new,
        };
        let drawn_from = |story: &Story, slug: &Slug| {
            let subject = story.subject(slug)?;
            Some(prompts::sheet_prompt(story, subject))
        };
        let mut unfit = self.library.sheets(&text.story)?;
        unfit.retain(|sheet| {
            let before = saved.as_ref().and_then(|s| drawn_from(s, &sheet.subject));
            before != drawn_from(&story, &sheet.subject)
        });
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
        let scenes = join(&manuscript, saved, scenes)?;
        let story = self.story(&text.story)?;
        let matched = self.matched(&text.story, text.session, scenes)?;
        matched.session.check(&story)?;
        for scene in &matched.session.scenes {
            domain::fits(&story, scene)?;
        }
        self.library
            .save_session(&text.story, &matched.session, &matched.renamed)?;
        self.book(text)
    }
}
