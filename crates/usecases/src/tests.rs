use std::sync::Arc;

use domain::{
    Cost, Image, NewAttempt, PictureName, Scene, Session, Slug, Story, Subject, SubjectKind,
};
use fakes::{
    CuttingShrinker, MemoryKeys, MemoryLibrary, MemoryPictures, PlainRenderer, PretendPainter,
};
use ports::driving::{
    AppError, Draft, DrawByHand, DrawScenes, ImportStory, KeepKey, MakeBooklet, PrepareSheets,
    Selection,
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
        shrinker: Arc::new(CuttingShrinker),
        painter: Some(painter.clone()),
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
fn a_picture_made_with_our_earlier_wording_is_outdated_only_once_the_scene_changes() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    let saved = NewAttempt {
        scene: 1,
        file: PictureName::parse("tale/old.png").unwrap(),
        model: "by hand".into(),
        prompt: "Draw one picture: wakes\n\
            \nUse the attached reference sheets exactly. Keep every face, body shape, \
            piece of clothing and color the same as in its sheet.\n\
            - Attached picture 1 is Fox: a red fox\n\
            \nShow each character only once. Add no text or lettering.\n\
            Make it friendly and not scary for a small child.\n\
            Style: ink\n"
            .into(),
        cost: Cost::ZERO,
    };
    app.library.add_attempt(&tale, 1, saved).unwrap();
    let outdated = || {
        let plan = app.prompts(&tale, 1, Selection::Missing).unwrap();
        plan.outdated
    };
    assert!(outdated().is_empty());

    let mut changed = draft();
    changed.session.scenes[0].moment = "yawns".into();
    app.import(changed).unwrap();
    assert_eq!(outdated(), [1]);
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n by hand";

/// As `app`, but the user did not say who draws.
fn without_painter() -> UseCases {
    let (mut app, _) = app(PretendPainter::default());
    app.painter = None;
    app
}

#[test]
fn nothing_is_drawn_without_a_painter() {
    let app = without_painter();
    let tale = ready(&app);
    assert_eq!(
        app.plan(&tale, 1, Selection::Missing).unwrap_err(),
        AppError::NoPainter
    );
    assert_eq!(app.draw(&tale, 1, 1).unwrap_err(), AppError::NoPainter);
}

#[test]
fn by_hand_gets_the_same_prompt_and_sheets_as_a_painter() {
    let (app, painter) = app(PretendPainter::default());
    let tale = ready(&app);
    app.draw(&tale, 1, 2).unwrap();
    let plan = app.prompts(&tale, 1, Selection::Missing).unwrap();
    let scenes: Vec<_> = plan.scenes.iter().map(|s| s.scene).collect();
    assert_eq!(scenes, [1, 3]);

    let plan = app.prompts(&tale, 1, Selection::Scene(2)).unwrap();
    let sent = &painter.requests()[0];
    assert_eq!(plan.scenes.len(), 1);
    assert_eq!(plan.scenes[0].prompt, sent.prompt);
    let load = |name| app.pictures.load(name).unwrap();
    let sheets: Vec<_> = plan.scenes[0].sheets.iter().map(load).collect();
    assert_eq!(sheets, sent.sheets);
    assert!(app.prompts(&tale, 1, Selection::Scene(9)).is_err());
}

#[test]
fn by_hand_follows_the_rules_of_drawing() {
    let app = without_painter();
    app.import(draft()).unwrap();
    let tale = slug("tale");
    assert!(matches!(
        app.prompts(&tale, 1, Selection::Missing),
        Err(AppError::Rule(_))
    ));
    assert!(matches!(
        app.accept(&tale, 1, 1, PNG.to_vec()),
        Err(AppError::Rule(_))
    ));
}

#[test]
fn a_picture_made_by_hand_is_a_new_chosen_attempt_that_can_go_out_of_date() {
    let (app, _) = app(PretendPainter::costing(50_400));
    let tale = ready(&app);
    let drawn = app.draw(&tale, 1, 1).unwrap();
    let made = app.accept(&tale, 1, 1, PNG.to_vec()).unwrap();
    assert_eq!((made.number, made.chosen), (2, true));
    assert_eq!((made.model.as_str(), made.cost), ("by hand", Cost::ZERO));
    assert_eq!(made.prompt, drawn.prompt);
    assert_eq!(app.pictures.load(&made.file).unwrap().bytes, PNG);
    app.pictures.load(&drawn.file).unwrap();

    let mut changed = draft();
    changed.session.scenes[0].moment = "yawns".into();
    app.import(changed).unwrap();
    let plan = app.prompts(&tale, 1, Selection::Missing).unwrap();
    assert_eq!(plan.outdated, [1]);
    app.accept(&tale, 1, 1, PNG.to_vec()).unwrap();
    let plan = app.prompts(&tale, 1, Selection::Missing).unwrap();
    assert!(plan.outdated.is_empty());
}

#[test]
fn only_pictures_for_known_scenes_are_accepted() {
    let app = without_painter();
    let tale = ready(&app);
    for bad in [&b"hello"[..], b"", b"<svg/>"] {
        assert_eq!(
            app.accept(&tale, 1, 1, bad.to_vec()).unwrap_err(),
            AppError::NotAPicture
        );
    }
    assert_eq!(
        app.accept(&tale, 1, 9, PNG.to_vec()).unwrap_err(),
        AppError::NotFound("scene 9".into())
    );
    assert!(app.library.attempts(&tale, 1).unwrap().is_empty());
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

/// A PNG as far as the fakes can tell.
fn png(bytes: usize) -> Image {
    let mut data = PNG.to_vec();
    data.resize(bytes, b'x');
    Image::from_bytes(data).unwrap()
}

#[test]
fn big_sheets_are_sent_smaller_and_stay_approved_and_whole() {
    use ports::driven::Painter;
    let (app, painter) = app(PretendPainter::default());
    let tale = slug("tale");
    let mut heavy = draft();
    heavy.sheets[0].1 = png(6_000_000);
    app.import(heavy.clone()).unwrap();
    app.approve(&tale, &slug("fox")).unwrap();
    app.draw(&tale, 1, 1).unwrap();
    let sent = &painter.requests()[0].sheets[0];
    assert_eq!(sent.bytes.len(), painter.sheet_limit().bytes);

    let sheet = app.library.sheets(&tale).unwrap().remove(0);
    assert!(sheet.approved);
    assert!(app.pictures.load(&sheet.file).unwrap() == heavy.sheets[0].1);
    assert!(app.import(heavy).unwrap().is_empty());
}

#[test]
fn a_sheet_that_cannot_be_opened_is_never_sent() {
    let (app, painter) = app(PretendPainter::default());
    let mut bad = draft();
    bad.sheets[0].1 = image("broken");
    app.import(bad).unwrap();
    app.approve(&slug("tale"), &slug("fox")).unwrap();
    let error = app.draw(&slug("tale"), 1, 1).unwrap_err().to_string();
    assert!(error.contains("sheet for fox"), "{error}");
    assert!(error.contains("Nothing was sent"), "{error}");
    assert!(painter.requests().is_empty());
}
