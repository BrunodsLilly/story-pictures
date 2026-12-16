use std::sync::Arc;

use domain::{Image, Scene, Session, Slug, Story, Subject, SubjectKind};
use fakes::{MemoryKeys, MemoryLibrary, MemoryPictures, PlainRenderer, PretendPainter};
use ports::driving::{
    AppError, Draft, DrawScenes, ImportStory, KeepKey, MakeBooklet, PrepareSheets, Selection,
};

use crate::UseCases;

fn slug(text: &str) -> Slug {
    Slug::parse(text).unwrap()
}

fn image(text: &str) -> Image {
    Image::from_bytes(format!("<svg>{text}</svg>").into_bytes()).unwrap()
}

fn app(painter: PretendPainter) -> (UseCases, Arc<PretendPainter>) {
    let painter = Arc::new(painter);
    let app = UseCases {
        library: Arc::new(MemoryLibrary::default()),
        pictures: Arc::new(MemoryPictures::default()),
        painter: painter.clone(),
        renderer: Arc::new(PlainRenderer),
        keys: Arc::new(MemoryKeys::default()),
    };
    (app, painter)
}

fn draft() -> Draft {
    let scene = |number, moment: &str| Scene {
        number,
        moment: moment.into(),
        cue: format!("cue {number}"),
        page: None,
        subjects: vec![slug("fox")],
    };
    Draft {
        story: Story {
            slug: slug("tale"),
            title: "Tale".into(),
            style: "ink".into(),
            subjects: vec![Subject {
                slug: slug("fox"),
                name: "Fox".into(),
                kind: SubjectKind::Character,
                description: "a red fox".into(),
            }],
        },
        session: Session {
            number: 1,
            scenes: vec![scene(1, "wakes"), scene(2, "runs"), scene(3, "sleeps")],
        },
        sheets: vec![(slug("fox"), image("fox"))],
    }
}

fn ready(app: &UseCases) -> Slug {
    assert_eq!(app.import(draft()).unwrap(), [slug("fox")]);
    app.approve(&slug("tale"), &slug("fox")).unwrap();
    slug("tale")
}

#[test]
fn nothing_is_drawn_before_the_sheet_is_approved() {
    let (app, painter) = app(PretendPainter::default());
    app.import(draft()).unwrap();
    let tale = slug("tale");
    assert!(matches!(
        app.plan(&tale, 1, Selection::Missing),
        Err(AppError::Rule(_))
    ));
    assert!(app.draw(&tale, 1, 1).is_err());
    assert_eq!(painter.requests().len(), 0);
}

#[test]
fn draws_only_what_is_missing_and_sends_the_sheet() {
    let (app, painter) = app(PretendPainter::costing(50_400));
    let tale = ready(&app);
    let plan = app.plan(&tale, 1, Selection::Missing).unwrap();
    assert_eq!(plan.scenes, [1, 2, 3]);
    assert_eq!(plan.cost.as_micros(), 151_200);
    app.draw(&tale, 1, 2).unwrap();
    let plan = app.plan(&tale, 1, Selection::Missing).unwrap();
    assert_eq!(plan.scenes, [1, 3]);
    let requests = painter.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].sheets, [image("fox")]);
    assert!(requests[0].prompt.contains("a red fox"));
}

#[test]
fn a_failed_picture_keeps_the_earlier_ones() {
    let (app, _) = app(PretendPainter::failing_after(1));
    let tale = ready(&app);
    app.draw(&tale, 1, 1).unwrap();
    assert!(matches!(app.draw(&tale, 1, 2), Err(AppError::Outside(_))));
    let plan = app.plan(&tale, 1, Selection::Missing).unwrap();
    assert_eq!(plan.scenes, [2, 3]);
}

#[test]
fn a_redo_adds_an_attempt_and_the_old_one_can_come_back() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    let first = app.draw(&tale, 1, 1).unwrap();
    let second = app.draw(&tale, 1, 1).unwrap();
    assert_eq!((first.number, second.number), (1, 2));
    assert_ne!(first.file, second.file);
    app.choose(&tale, 1, 1, 1).unwrap();
    assert!(app.choose(&tale, 1, 1, 7).is_err());
    let attempts = app.library.attempts(&tale, 1).unwrap();
    let chosen: Vec<_> = attempts.iter().filter(|a| a.chosen).collect();
    assert_eq!(chosen.len(), 1);
    assert_eq!(chosen[0].number, 1);
}

#[test]
fn the_booklet_waits_for_every_scene() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    app.draw(&tale, 1, 2).unwrap();
    assert_eq!(
        app.make(&tale, 1).unwrap_err(),
        AppError::NotDrawn(vec![1, 3])
    );
    app.draw(&tale, 1, 1).unwrap();
    app.draw(&tale, 1, 3).unwrap();
    let booklet = app.make(&tale, 1).unwrap();
    assert_eq!(booklet.pages, 3);
    assert_eq!(booklet.document, "Tale 1\n1 cue 1\n2 cue 2\n3 cue 3\n");
    assert!(booklet.outdated.is_empty());
}

#[test]
fn changed_words_are_reported_and_not_redrawn_by_themselves() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    for scene in 1..=3 {
        app.draw(&tale, 1, scene).unwrap();
    }
    let mut changed = draft();
    changed.session.scenes[1].moment = "jumps".into();
    changed.session.scenes[2].cue = "a new cue".into();
    assert!(app.import(changed).unwrap().is_empty());
    let plan = app.plan(&tale, 1, Selection::Missing).unwrap();
    assert!(plan.scenes.is_empty());
    assert_eq!(plan.outdated, [2]);
    assert_eq!(app.make(&tale, 1).unwrap().outdated, [2]);
    app.draw(&tale, 1, 2).unwrap();
    assert!(app.make(&tale, 1).unwrap().outdated.is_empty());
}

#[test]
fn a_new_sheet_needs_approval_again_but_the_same_one_does_not() {
    let (app, _) = app(PretendPainter::default());
    ready(&app);
    assert!(app.import(draft()).unwrap().is_empty());
    let mut changed = draft();
    changed.sheets[0].1 = image("another fox");
    assert_eq!(app.import(changed).unwrap(), [slug("fox")]);
}

#[test]
fn a_key_is_kept_and_a_bad_one_changes_nothing() {
    let (app, _) = app(PretendPainter::default());
    app.keep("first").unwrap();
    app.keep(" second\n").unwrap();
    let error = app.keep("not a key").unwrap_err();
    assert!(!error.to_string().contains("not a key"), "{error}");
    assert_eq!(app.keys.load().unwrap().unwrap().reveal(), "second");
}

#[test]
fn a_later_session_can_use_earlier_characters() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    let mut next = draft();
    next.story.subjects.clear();
    next.sheets.clear();
    next.session.number = 2;
    app.import(next).unwrap();
    let plan = app.plan(&tale, 2, Selection::Missing).unwrap();
    assert_eq!(plan.scenes, [1, 2, 3]);
}
