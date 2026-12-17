//! Turning a text into scenes whose words stay the author's.

use std::sync::Arc;

use domain::{Audience, Cost, DomainError, PlannedScene, SceneId, Span, Subject, SubjectKind};
use fakes::{PretendPainter, ScriptedThinker};
use person::AllowChanges;
use ports::driving::{
    AppError, AppResult, Book, BookOrder, BookText, DrawPlan, DrawScenes, ImportStory, Look,
    PlanBook, RunId, Selection, ShowSheets, Think,
};

use super::{app, approve, draft, id, image, numbers, slug};
use crate::UseCases;

const TEXT: &str =
    "Fen woke up.  He ran,\nand ran. He saw a *red*\nkite! It flew off.\n\nGood night.\n";

fn text() -> BookText {
    BookText {
        story: slug("tale"),
        session: 1,
        text: TEXT.into(),
        audience: Audience::Child,
        pace: 10,
    }
}

/// Any run in which the person has not asked for anything.
fn run() -> RunId {
    RunId("quiet".into())
}

fn subject(name: &str, kind: SubjectKind, description: &str) -> Subject {
    Subject {
        slug: slug(name),
        name: name.to_uppercase(),
        kind,
        description: description.into(),
    }
}

fn look() -> Look {
    Look {
        title: Some("Tale".into()),
        style: Some("ink".into()),
        subjects: vec![subject("fox", SubjectKind::Character, "a red fox")],
    }
}

fn scene(first: u32, last: u32, cue: &str) -> PlannedScene {
    PlannedScene {
        id: None,
        span: Span { first, last },
        moment: format!("the fox at {cue}"),
        cue: cue.into(),
        subjects: vec![slug("fox")],
    }
}

/// The fox wakes and runs, then loses the kite and sleeps.
fn planned() -> (UseCases, Book) {
    let (app, _) = app(PretendPainter::default());
    app.set_look(&run(), &text(), look()).unwrap();
    let scenes = vec![scene(1, 2, "and ran"), scene(3, 5, "good night")];
    let book = app.set_scenes(&text(), scenes).unwrap();
    (app, book)
}

fn words(book: &Book) -> String {
    let texts = book.scenes.iter().map(|s| s.scene.text.clone().unwrap());
    texts.collect()
}

fn ids(book: &Book) -> Vec<SceneId> {
    book.scenes.iter().map(|s| s.scene.id.clone()).collect()
}

fn rule(result: AppResult<Book>) -> DomainError {
    match result.unwrap_err() {
        AppError::Rule(error) => error,
        other => panic!("{other}"),
    }
}

#[test]
fn a_new_text_is_numbered_and_has_no_scenes() {
    let (app, _) = app(PretendPainter::default());
    let book = app.book(&text()).unwrap();
    assert_eq!(book.pieces.len(), 5);
    assert_eq!(book.pieces.concat(), TEXT);
    assert_eq!((book.words, book.story, book.scenes), (17, None, vec![]));
}

#[test]
fn scenes_keep_the_words_to_the_letter() {
    let (_, book) = planned();
    assert_eq!(words(&book), TEXT);
    assert_eq!(book.scenes[0].scene.cue, "and ran.");
    assert_eq!((book.scenes[0].words, book.scenes[1].words), (7, 10));
}

#[test]
fn a_part_can_be_planned_anew_and_the_rest_stays() {
    let (app, before) = planned();
    let old = ids(&before);
    let more = vec![scene(3, 3, "red kite"), scene(4, 5, "good night")];
    let book = app.set_scenes(&text(), more).unwrap();
    assert_eq!(words(&book), TEXT);
    assert_eq!(book.scenes.len(), 3);
    assert_eq!(book.scenes[0], before.scenes[0]);

    // Scene 2 also has piece 3, which must not get lost.
    let part = app.set_scenes(&text(), vec![scene(1, 1, "woke up")]);
    assert_eq!(rule(part), DomainError::PiecesLeft { first: 2, last: 2 });
    assert_eq!(app.book(&text()).unwrap(), book);

    let one = app.set_scenes(&text(), vec![scene(1, 5, "good night")]);
    let one = one.unwrap();
    assert_eq!((one.scenes.len(), words(&one).as_str()), (1, TEXT));
    assert_eq!(ids(&one), [old[1].clone()]);
}

#[test]
fn a_new_plan_must_say_which_pictured_scene_is_which() {
    let (app, book) = planned();
    let fox = slug("fox");
    let sheet = image("fox");
    let mut import = draft();
    import.session = 9;
    import.sheets = vec![(fox, sheet)];
    app.import(import).unwrap();
    approve(&app);
    let old = ids(&book)[1].clone();
    let draw = |scenes| -> DrawPlan {
        let plan = DrawScenes::plan(&app, &slug("tale"), 1, scenes).unwrap();
        person::AcceptCost::accept_cost(&app, &plan.quote, plan.cost).unwrap();
        for scene in &plan.scenes {
            DrawScenes::draw(&app, &plan.quote, &scene.id).unwrap();
        }
        plan
    };
    assert_eq!(numbers(&draw(Selection::Missing).scenes), [1, 2]);
    // Named out of order and twice, drawn once and in order.
    let again = Selection::These(vec![old.clone(), id("and-ran"), old.clone()]);
    assert_eq!(numbers(&draw(again).scenes), [1, 2]);
    let unknown = Selection::These(vec![id("nobody")]);
    assert!(DrawScenes::plan(&app, &slug("tale"), 1, unknown).is_err());

    let mut more = vec![scene(3, 3, "red kite"), scene(4, 5, "flew off")];
    let unclear = rule(app.set_scenes(&text(), more.clone()));
    assert!(matches!(unclear, DomainError::UnclearScenes { .. }));
    more[1].id = Some(old.clone());
    let book = app.set_scenes(&text(), more).unwrap();
    assert_eq!(ids(&book)[2], old);
}

#[test]
fn a_plan_with_too_many_sheets_for_this_painter_is_refused_before_they_are_drawn() {
    let (app, _) = app(PretendPainter::default().taking(1));
    let mut look = look();
    let hat = subject("hat", SubjectKind::Thing, "a tall hat");
    look.subjects.push(hat);
    app.set_look(&run(), &text(), look).unwrap();
    let mut scenes = vec![scene(1, 2, "and ran"), scene(3, 5, "good night")];
    scenes[1].subjects.push(slug("hat"));
    let error = app.set_scenes(&text(), scenes.clone()).unwrap_err();
    let expected = AppError::TooManySheets {
        scene: 2,
        count: 2,
        most: 1,
    };
    assert_eq!(error, expected);
    assert!(app.book(&text()).unwrap().scenes.is_empty());
    scenes[1].subjects.pop();
    app.set_scenes(&text(), scenes).unwrap();
}

#[test]
fn scenes_far_from_the_pace_are_pointed_out() {
    let (app, _) = planned();
    let far = |pace, scenes| {
        let text = BookText { pace, ..text() };
        let book = app.set_scenes(&text, scenes).unwrap();
        book.scenes.iter().map(|s| s.far_off).collect::<Vec<_>>()
    };
    let all = || vec![scene(1, 5, "good night")];
    assert_eq!(far(10, all()), [true]);
    assert_eq!(far(17, all()), [false]);
    // Too short, but the last has no more words to take.
    assert_eq!(far(40, all()), [false]);
    let two = || vec![scene(1, 1, "woke up"), scene(2, 5, "good night")];
    assert_eq!(far(10, two()), [true, false]);
}

#[test]
fn a_story_with_other_words_is_left_alone() {
    let (app, before) = planned();
    let other = BookText {
        text: TEXT.replace("ran", "hopped"),
        ..text()
    };
    let refused = AppError::OtherWords {
        story: slug("tale"),
        session: 1,
    };
    assert_eq!(app.book(&other).unwrap_err(), refused);
    assert_eq!(app.set_look(&run(), &other, look()).unwrap_err(), refused);
    let all = vec![scene(1, 5, "good night")];
    assert_eq!(app.set_scenes(&other, all).unwrap_err(), refused);
    assert_eq!(app.book(&text()).unwrap(), before);
    // Another session of the same story knows its characters.
    let next = BookText {
        session: 2,
        ..other
    };
    let book = app.book(&next).unwrap();
    assert!(book.story.is_some() && book.scenes.is_empty());

    // Written by hand, with no words.
    let mut by_hand = draft();
    by_hand.session = 3;
    app.import(by_hand).unwrap();
    let third = BookText {
        session: 3,
        ..text()
    };
    assert!(matches!(
        app.book(&third),
        Err(AppError::OtherWords { session: 3, .. })
    ));
}

/// The fox's sheet is approved, and session 2 of the tale is new.
fn approved() -> (UseCases, RunId, BookText) {
    let (mut app, _) = app(PretendPainter::costing(1));
    app.thinker = Some(Arc::new(ScriptedThinker::new(vec![])));
    super::ready(&app);
    let run = app.open().unwrap();
    let next = BookText {
        session: 2,
        ..text()
    };
    (app, run, next)
}

fn fox_is_approved(app: &UseCases) -> bool {
    app.sheet(&slug("tale"), &slug("fox")).unwrap().approved
}

#[test]
fn a_changed_look_takes_back_the_approval_of_the_sheets_it_no_longer_fits() {
    let (app, run, next) = approved();
    app.allow_changes(&run).unwrap();
    let mut look = Look {
        title: Some("Another title".into()),
        ..look()
    };
    look.subjects[0].name = "Fox".into();
    look.subjects
        .push(subject("owl", SubjectKind::Character, "an owl"));
    assert_eq!(app.set_look(&run, &next, look.clone()).unwrap(), []);
    assert!(fox_is_approved(&app));
    look.subjects[0].description = "an old fox".into();
    let redrawn = [slug("fox")];
    assert_eq!(app.set_look(&run, &next, look.clone()).unwrap(), redrawn);
    assert!(!fox_is_approved(&app));
    approve(&app);
    look.style = Some("oil".into());
    assert_eq!(app.set_look(&run, &next, look).unwrap(), redrawn);
    assert!(!fox_is_approved(&app));
}

#[test]
fn an_approved_look_stays_until_the_person_asks_for_something_in_that_run() {
    let (app, run, next) = approved();
    let before = app.book(&next).unwrap().story;
    let fox = |name: &str, kind, description| Subject {
        name: name.into(),
        ..subject("fox", kind, description)
    };
    let character = SubjectKind::Character;
    let owl = || subject("owl", character, "an owl");
    let look = |style: Option<&str>, subjects| Look {
        title: None,
        style: style.map(Into::into),
        subjects,
    };
    let same = || fox("Fox", character, "a red fox");
    let tries = [
        (look(Some("oil"), vec![owl()]), true, false),
        (
            look(None, vec![fox("Fox", character, "old"), owl()]),
            false,
            true,
        ),
        (
            look(None, vec![fox("Vix", character, "a red fox")]),
            false,
            true,
        ),
        (
            look(None, vec![fox("Fox", SubjectKind::Thing, "a red fox")]),
            false,
            true,
        ),
        (
            look(Some("oil"), vec![fox("Fox", character, "old")]),
            true,
            true,
        ),
        (look(Some("oil"), vec![same()]), true, false),
    ];
    // In another run the person did ask, which counts only there.
    let other = app.open().unwrap();
    app.allow_changes(&other).unwrap();
    assert!(app.asked(&other) && !app.asked(&run));
    for unasked in [&run, &RunId("unknown".into())] {
        for (look, style, fox) in tries.clone() {
            let subjects = if fox { vec![slug("fox")] } else { vec![] };
            let refused = AppError::LookApproved { style, subjects };
            assert_eq!(app.set_look(unasked, &next, look), Err(refused));
            assert_eq!(app.book(&next).unwrap().story, before);
            assert!(fox_is_approved(&app));
        }
    }
    assert!(app.allow_changes(&RunId("unknown".into())).is_err());

    // Someone new can come in, and change while nobody has approved their sheet.
    for looks in ["an owl", "a barn owl"] {
        let new = vec![same(), subject("owl", character, looks)];
        assert_eq!(app.set_look(&run, &next, look(None, new)), Ok(vec![]));
        assert!(fox_is_approved(&app));
    }

    app.allow_changes(&run).unwrap();
    let (changed, ..) = tries[4].clone();
    assert_eq!(app.set_look(&run, &next, changed), Ok(vec![slug("fox")]));
    let story = app.book(&next).unwrap().story.unwrap();
    assert_eq!((story.style.as_str(), story.subjects.len()), ("oil", 2));
    assert!(!fox_is_approved(&app));
}

#[test]
fn what_is_left_out_or_only_spaced_otherwise_stays_to_the_letter() {
    let (app, _) = app(PretendPainter::default());
    let nothing = Look {
        title: None,
        style: None,
        subjects: vec![],
    };
    let error = app.set_look(&run(), &text(), nothing.clone()).unwrap_err();
    assert_eq!(error.to_string(), "the story title is empty");

    // A file written by hand may have line breaks, and more letters than a model may.
    let mut import = draft();
    import.session = 2;
    import.story.style = "ink,\n  thin lines ".into();
    import.story.subjects[0].description = format!("a red fox\n{}", "x".repeat(900));
    app.import(import.clone()).unwrap();
    approve(&app);
    let mut retyped = Look {
        title: Some(" Tale".into()),
        style: Some("ink, thin lines".into()),
        subjects: import.story.subjects.clone(),
    };
    retyped.subjects[0].description = format!("a red  fox {}", "x".repeat(900));
    for look in [nothing, retyped] {
        assert_eq!(app.set_look(&run(), &text(), look).unwrap(), []);
        let saved = app.book(&text()).unwrap().story.unwrap();
        assert_eq!(saved, import.story);
        assert!(app.sheet(&slug("tale"), &slug("fox")).unwrap().approved);
    }
}

#[test]
fn what_a_model_writes_is_kept_short_and_on_one_line() {
    let (app, _) = planned();
    let mut odd = look();
    odd.subjects[0].description = " a red\n\nfox\u{1b}[2K ".into();
    app.set_look(&run(), &text(), odd).unwrap();
    let story = app.book(&text()).unwrap().story.unwrap();
    assert_eq!(story.subjects[0].description, "a red fox[2K");

    let mut long = look();
    long.subjects[0].description = "x".repeat(801);
    let mut many = look();
    many.subjects = (0..31)
        .map(|i| subject(&format!("s{i}"), SubjectKind::Thing, "a thing"))
        .collect();
    let mut twice = look();
    twice.subjects.push(look().subjects[0].clone());
    for bad in [long, many, twice] {
        assert!(app.set_look(&run(), &text(), bad).is_err());
    }
    let crowd: Vec<_> = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|n| subject(n, SubjectKind::Character, "someone"))
        .collect();
    let names: Vec<_> = crowd.iter().map(|s| s.slug.clone()).collect();
    let subjects = Look {
        subjects: crowd,
        ..look()
    };
    app.set_look(&run(), &text(), subjects).unwrap();
    let mut all = scene(1, 5, "good night");
    all.subjects = names;
    let error = rule(app.set_scenes(&text(), vec![all.clone()]));
    assert_eq!(error, DomainError::TooManyCharacters { scene: 1, count: 5 });
    all.subjects = vec![slug("ghost")];
    let error = rule(app.set_scenes(&text(), vec![all]));
    assert!(matches!(error, DomainError::UnknownSubject { .. }));
    assert!(matches!(
        rule(app.set_scenes(&text(), vec![])),
        DomainError::Empty(_)
    ));
}

#[test]
fn the_number_of_pictures_has_a_limit() {
    let (app, _) = app(PretendPainter::costing(Cost::ZERO.as_micros()));
    let long = BookText {
        text: "A word. ".repeat(1_001),
        ..text()
    };
    let error = rule(app.book(&long));
    assert!(matches!(error, DomainError::TooManyPictures { .. }));
    let calm = BookText { pace: 11, ..long };
    assert!(app.book(&calm).is_ok());
    let error = rule(app.book(&BookText { pace: 0, ..text() }));
    assert!(matches!(error, DomainError::BadPace { .. }));
}

/// Pages of 4, 4, 4, 13 and 4 words. Three of them end with the same ones, and two are
/// the same.
const PAGES: &str = "Up, Tom!\nHop, hop.\n\nBath, Tom!\nHop, hop.\n\nUp, Tom!\nHop, hop.\n\n\
    Big duck. Red duck.\nWet duck. Shy duck.\nQuack, quack, quack, quack, quack!\n\n\
    Night, night, Tom. Night.\n";

fn toddlers() -> BookText {
    BookText {
        text: PAGES.into(),
        audience: Audience::Toddler,
        pace: 8,
        ..text()
    }
}

fn order(session: u32, audience: Option<Audience>) -> BookOrder {
    BookOrder {
        story: slug("tale"),
        session,
        text: PAGES.into(),
        audience,
        pace: None,
    }
}

/// One scene for each of these pages, as first piece, last piece and cue.
fn by_page(app: &UseCases) -> Vec<PlannedScene> {
    let unplanned = BookText {
        session: 99,
        ..toddlers()
    };
    let pages = app.book(&unplanned).unwrap().pages;
    let cues = ["Hop, hop", "Hop, hop", "Hop, hop", "quack", "Night"];
    let scenes = pages.iter().zip(cues);
    scenes
        .map(|(page, cue)| scene(page.span.first, page.span.last, cue))
        .collect()
}

#[test]
fn a_toddlers_book_keeps_its_audience_without_hearing_it_again() {
    let (app, _) = app(PretendPainter::default());
    let filled = |session, named| {
        let text = app.text(order(session, named)).unwrap();
        (text.audience, text.pace)
    };
    let (child, toddler) = ((Audience::Child, 40), (Audience::Toddler, 8));
    assert_eq!(filled(1, None), child);
    assert_eq!(filled(1, Some(Audience::Toddler)), toddler);
    let named = BookOrder {
        pace: Some(5),
        ..order(1, Some(Audience::Toddler))
    };
    assert_eq!(app.text(named).unwrap().pace, 5);
    // Asking saves nothing.
    assert_eq!(filled(1, None), child);

    app.set_look(&run(), &toddlers(), look()).unwrap();
    app.set_scenes(&toddlers(), by_page(&app)).unwrap();
    assert_eq!(filled(1, None), toddler);
    assert_eq!(app.text(order(1, None)).unwrap(), toddlers());
    // The next session is for the same, unless the person says otherwise.
    assert_eq!(filled(2, None), toddler);
    assert_eq!(filled(2, Some(Audience::Child)), child);
    assert_eq!(filled(3, None), child);

    // A story file has no word for it, so it changes nothing.
    app.import(draft()).unwrap();
    assert_eq!(filled(1, None), toddler);
}

#[test]
fn a_planned_book_is_never_turned_into_one_for_somebody_else() {
    let (app, run, _) = approved();
    let mut by_hand = draft();
    by_hand.session = 7;
    app.import(by_hand).unwrap();
    app.set_scenes(&toddlers_next(), by_page(&app)).unwrap();
    // Also when the person has said something, and whichever came first.
    app.allow_changes(&run).unwrap();
    for (session, saved, wanted) in [
        (2, Audience::Toddler, Audience::Child),
        (7, Audience::Child, Audience::Toddler),
    ] {
        let text = app.text(order(session, Some(wanted))).unwrap();
        let before = app.library.session(&slug("tale"), session).unwrap();
        let refused = AppError::OtherAudience {
            story: slug("tale"),
            session,
            saved,
            wanted,
        };
        let mut other = look();
        other.style = Some("bold shapes".into());
        assert_eq!(app.book(&text).unwrap_err(), refused);
        assert_eq!(app.set_look(&run, &text, other).unwrap_err(), refused);
        let all = app.set_scenes(&text, by_page(&app));
        assert_eq!(all.unwrap_err(), refused);
        assert_eq!(app.library.session(&slug("tale"), session).unwrap(), before);
    }
    assert!(fox_is_approved(&app));
    assert_eq!(app.story(&slug("tale")).unwrap().style, "ink");
}

fn toddlers_next() -> BookText {
    BookText {
        session: 2,
        ..toddlers()
    }
}

#[test]
fn only_a_toddlers_book_can_have_fewer_than_ten_words_for_each_picture() {
    let (app, _) = app(PretendPainter::default());
    let book = |audience, pace| {
        app.book(&BookText {
            audience,
            pace,
            ..text()
        })
    };
    assert!(book(Audience::Child, 10).is_ok());
    assert!(book(Audience::Toddler, 3).is_ok());
    for (audience, pace, fewest) in [(Audience::Child, 9, 10), (Audience::Toddler, 2, 3)] {
        let error = rule(book(audience, pace));
        assert!(
            matches!(error, DomainError::BadPace { least, .. } if least == fewest),
            "{error}"
        );
    }
}

#[test]
fn a_short_page_is_never_too_short_or_too_long_but_a_torn_or_joined_one_is() {
    let (app, _) = app(PretendPainter::default());
    app.set_look(&run(), &toddlers(), look()).unwrap();
    let far = |scenes| {
        let book = app.set_scenes(&toddlers(), scenes).unwrap();
        assert_eq!(words(&book), PAGES);
        let far = book.scenes.iter().map(|s| (s.words, s.far_off));
        far.collect::<Vec<_>>()
    };
    let whole = [(4, false), (4, false), (4, false), (13, false), (4, false)];
    assert_eq!(far(by_page(&app)), whole);

    // The ducks and the good night in one, and the first page in two.
    let mut torn = by_page(&app);
    let last = torn.pop().unwrap();
    torn[3].span.last = last.span.last;
    torn.splice(..1, [scene(1, 1, "Tom"), scene(2, 2, "hop")]);
    assert_eq!(
        far(torn),
        [(2, true), (2, true), (4, false), (4, false), (17, true)]
    );
}

#[test]
fn a_page_keeps_its_picture_although_others_end_with_the_same_words() {
    let (app, run, _) = approved();
    let text = toddlers_next();
    let mut first = by_page(&app);
    let before = ids(&app.set_scenes(&text, first.clone()).unwrap());
    assert_eq!(
        before[..3],
        [id("hop-hop"), id("hop-hop-2"), id("hop-hop-3")]
    );
    // Only the bath has a picture.
    let bath = Selection::These(vec![before[1].clone()]);
    let plan = DrawScenes::plan(&app, &slug("tale"), 2, bath).unwrap();
    person::AcceptCost::accept_cost(&app, &plan.quote, plan.cost).unwrap();
    DrawScenes::draw(&app, &plan.quote, &before[1]).unwrap();

    // All of it planned anew, by a model that forgets the ids. Now another page has the
    // cue that only the bath had, and the bath has one of its own.
    app.allow_changes(&run).unwrap();
    for scene in &mut first {
        scene.moment.push_str(", closer by");
    }
    first[0].cue = "Up, Tom".into();
    first[1].cue = "Bath, Tom".into();
    let after = app.set_scenes(&text, first).unwrap();
    assert_eq!(ids(&after), before);
}
