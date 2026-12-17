mod plan;
mod sheets;
mod spending;
mod thinking;

use std::sync::Arc;

use domain::{
    Cost, DomainError, Image, NewAttempt, PictureName, Provider, SceneId, SceneName, SceneRef,
    Slug, Story, Subject, SubjectKind, WrittenScene,
};
use fakes::{
    CuttingShrinker, MemoryKeys, MemoryLibrary, MemoryPictures, PlainRenderer, PretendPainter,
};
use person::{AcceptCost, ApproveSheets, KeepKey};
use ports::driving::{
    AppError, AppResult, BookletOrder, Draft, DrawByHand, DrawPlan, DrawScenes, Edition,
    ImportStory, MakeBooklet, NewPicture, QuoteId, Selection, ShowScenes, ShowSheets,
};

use crate::{Budgets, Quotes, UseCases};

fn slug(text: &str) -> Slug {
    Slug::parse(text).unwrap()
}

fn id(text: &str) -> SceneId {
    SceneId::parse(text).unwrap()
}

fn at(number: u32) -> SceneRef {
    SceneRef::Number(number)
}

fn numbers(scenes: &[SceneName]) -> Vec<u32> {
    scenes.iter().map(|s| s.number).collect()
}

const PRINT: BookletOrder = BookletOrder {
    edition: Edition::Print,
    words: true,
};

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
        thinker: None,
        quotes: Quotes::default(),
        budgets: Budgets::default(),
    };
    (app, painter)
}

fn draft() -> Draft {
    let scene = |number, moment: &str| WrittenScene {
        id: None,
        moment: moment.into(),
        cue: format!("cue {number}"),
        page: None,
        subjects: vec![slug("fox")],
        text: None,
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
        session: 1,
        scenes: vec![scene(1, "wakes"), scene(2, "runs"), scene(3, "sleeps")],
        sheets: vec![(slug("fox"), image("fox"))],
    }
}

/// Looks at the fox's sheet and approves it.
fn approve(app: &UseCases) {
    let (tale, fox) = (slug("tale"), slug("fox"));
    let seen = app.sheet(&tale, &fox).unwrap().file;
    app.approve(&tale, &fox, &seen).unwrap();
}

fn ready(app: &UseCases) -> Slug {
    assert_eq!(app.import(draft()).unwrap().unapproved, [slug("fox")]);
    approve(app);
    slug("tale")
}

/// Quotes one scene, says yes and draws it.
fn draw(app: &UseCases, scene: u32) -> AppResult<NewPicture> {
    let plan = app.plan(&slug("tale"), 1, Selection::Scene(at(scene)))?;
    app.accept_cost(&plan.quote, plan.cost)?;
    app.draw(&plan.quote, &plan.scenes[0].id)
}

/// A yes to the cost of every scene with no picture.
fn accepted(app: &UseCases) -> DrawPlan {
    let plan = app.plan(&slug("tale"), 1, Selection::Missing).unwrap();
    app.accept_cost(&plan.quote, plan.cost).unwrap();
    plan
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
    assert!(draw(&app, 1).is_err());
    assert_eq!(painter.requests().len(), 0);
}

#[test]
fn a_scene_with_too_many_sheets_for_this_painter_gets_no_price() {
    let (app, painter) = app(PretendPainter::default().taking(1));
    let mut draft = draft();
    let mut owl = draft.story.subjects[0].clone();
    (owl.slug, owl.name) = (slug("owl"), "Owl".into());
    draft.story.subjects.push(owl);
    draft.sheets.push((slug("owl"), image("owl")));
    draft.scenes[1].subjects.push(slug("owl"));
    let tale = slug("tale");
    app.import(draft).unwrap();
    for subject in ["fox", "owl"] {
        let seen = app.sheet(&tale, &slug(subject)).unwrap().file;
        app.approve(&tale, &slug(subject), &seen).unwrap();
    }
    let error = app.plan(&tale, 1, Selection::Missing).unwrap_err();
    let expected = AppError::TooManySheets {
        scene: 2,
        count: 2,
        most: 1,
    };
    assert_eq!(error, expected);
    draw(&app, 1).unwrap();
    assert_eq!(painter.requests().len(), 1);
}

#[test]
fn draws_only_what_is_missing_and_sends_the_sheet() {
    let (app, painter) = app(PretendPainter::costing(50_400));
    let tale = ready(&app);
    let plan = app.plan(&tale, 1, Selection::Missing).unwrap();
    assert_eq!(numbers(&plan.scenes), [1, 2, 3]);
    assert_eq!(plan.cost.as_micros(), 151_200);
    draw(&app, 2).unwrap();
    let plan = app.plan(&tale, 1, Selection::Missing).unwrap();
    assert_eq!(numbers(&plan.scenes), [1, 3]);
    let requests = painter.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].sheets, [image("fox")]);
    assert!(requests[0].prompt.contains("a red fox"));
}

#[test]
fn a_failed_picture_keeps_the_earlier_ones() {
    let (app, _) = app(PretendPainter::failing_after(1));
    let tale = ready(&app);
    draw(&app, 1).unwrap();
    assert!(matches!(draw(&app, 2), Err(AppError::Outside(_))));
    let plan = app.plan(&tale, 1, Selection::Missing).unwrap();
    assert_eq!(numbers(&plan.scenes), [2, 3]);
}

#[test]
fn a_redo_adds_an_attempt_and_the_old_one_can_come_back() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    let first = draw(&app, 1).unwrap().attempt;
    let second = draw(&app, 1).unwrap().attempt;
    assert_eq!((first.number, second.number), (1, 2));
    assert_ne!(first.file, second.file);
    app.choose(&tale, 1, &at(1), 1).unwrap();
    assert!(app.choose(&tale, 1, &at(1), 7).is_err());
    let attempts = app.library.attempts(&tale, 1).unwrap();
    let chosen: Vec<_> = attempts.iter().filter(|a| a.chosen).collect();
    assert_eq!(chosen.len(), 1);
    assert_eq!(chosen[0].number, 1);
}

#[test]
fn the_booklet_waits_for_every_scene() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    draw(&app, 2).unwrap();
    let error = app.make(&tale, 1, PRINT).unwrap_err();
    assert_eq!(error.to_string(), "not drawn yet: scene 1, scene 3");
    draw(&app, 1).unwrap();
    draw(&app, 3).unwrap();
    let booklet = app.make(&tale, 1, PRINT).unwrap();
    assert_eq!(booklet.pages, 3);
    let lines: Vec<_> = booklet.document.lines().collect();
    assert_eq!(lines[0], "print: Tale 1");
    assert!(lines[3].starts_with("3 cue 3, "), "{lines:?}");
    assert!(booklet.outdated.is_empty());
}

#[test]
fn changed_words_are_reported_and_not_redrawn_by_themselves() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    for scene in 1..=3 {
        draw(&app, scene).unwrap();
    }
    let mut changed = draft();
    changed.scenes[1].moment = "jumps".into();
    changed.scenes[2].cue = "a new cue".into();
    assert!(app.import(changed).unwrap().unapproved.is_empty());
    let plan = app.plan(&tale, 1, Selection::Missing).unwrap();
    assert!(plan.scenes.is_empty());
    assert_eq!(numbers(&plan.outdated), [2]);
    assert_eq!(numbers(&app.make(&tale, 1, PRINT).unwrap().outdated), [2]);
    draw(&app, 2).unwrap();
    assert!(app.make(&tale, 1, PRINT).unwrap().outdated.is_empty());
}

#[test]
fn a_picture_made_with_our_earlier_wording_is_outdated_only_once_the_scene_changes() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    let saved = NewAttempt {
        scene: id("cue-1"),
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
    changed.scenes[0].moment = "yawns".into();
    app.import(changed).unwrap();
    assert_eq!(numbers(&outdated()), [1]);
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
    let quote = QuoteId("any".into());
    assert_eq!(
        app.draw(&quote, &id("cue-1")).unwrap_err(),
        AppError::NoPainter
    );
}

#[test]
fn by_hand_gets_the_same_prompt_and_sheets_as_a_painter() {
    let (app, painter) = app(PretendPainter::default());
    let tale = ready(&app);
    draw(&app, 2).unwrap();
    let plan = app.prompts(&tale, 1, Selection::Missing).unwrap();
    let scenes: Vec<_> = plan.scenes.iter().map(|s| s.scene.number).collect();
    assert_eq!(scenes, [1, 3]);

    let plan = app.prompts(&tale, 1, Selection::Scene(at(2))).unwrap();
    let sent = &painter.requests()[0];
    assert_eq!(plan.scenes.len(), 1);
    assert_eq!(plan.scenes[0].prompt, sent.prompt);
    let load = |name| app.pictures.load(name).unwrap();
    let sheets: Vec<_> = plan.scenes[0].sheets.iter().map(load).collect();
    assert_eq!(sheets, sent.sheets);
    assert!(app.prompts(&tale, 1, Selection::Scene(at(9))).is_err());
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
        app.accept(&tale, 1, &at(1), PNG.to_vec()),
        Err(AppError::Rule(_))
    ));
}

#[test]
fn a_picture_made_by_hand_is_a_new_chosen_attempt_that_can_go_out_of_date() {
    let (app, _) = app(PretendPainter::costing(50_400));
    let tale = ready(&app);
    let drawn = draw(&app, 1).unwrap().attempt;
    let made = app.accept(&tale, 1, &at(1), PNG.to_vec()).unwrap().attempt;
    assert_eq!((made.number, made.chosen), (2, true));
    assert_eq!((made.model.as_str(), made.cost), ("by hand", Cost::ZERO));
    assert_eq!(made.prompt, drawn.prompt);
    assert_eq!(app.pictures.load(&made.file).unwrap().bytes, PNG);
    app.pictures.load(&drawn.file).unwrap();

    let mut changed = draft();
    changed.scenes[0].moment = "yawns".into();
    app.import(changed).unwrap();
    let plan = app.prompts(&tale, 1, Selection::Missing).unwrap();
    assert_eq!(numbers(&plan.outdated), [1]);
    app.accept(&tale, 1, &at(1), PNG.to_vec()).unwrap();
    let plan = app.prompts(&tale, 1, Selection::Missing).unwrap();
    assert!(plan.outdated.is_empty());
}

#[test]
fn only_pictures_for_known_scenes_are_accepted() {
    let app = without_painter();
    let tale = ready(&app);
    for bad in [&b"hello"[..], b"", b"<svg/>"] {
        assert_eq!(
            app.accept(&tale, 1, &at(1), bad.to_vec()).unwrap_err(),
            AppError::NotAPicture
        );
    }
    assert_eq!(
        app.accept(&tale, 1, &at(9), PNG.to_vec()).unwrap_err(),
        AppError::NotFound("scene 9".into())
    );
    assert!(app.library.attempts(&tale, 1).unwrap().is_empty());
}

#[test]
fn a_new_sheet_needs_approval_again_but_the_same_one_does_not() {
    let (app, _) = app(PretendPainter::default());
    ready(&app);
    assert!(app.import(draft()).unwrap().unapproved.is_empty());
    let mut changed = draft();
    changed.sheets[0].1 = image("another fox");
    assert_eq!(app.import(changed).unwrap().unapproved, [slug("fox")]);
}

#[test]
fn a_sheet_replaced_after_it_was_looked_at_is_not_approved() {
    let (app, painter) = app(PretendPainter::default());
    let (tale, fox) = (slug("tale"), slug("fox"));
    app.import(draft()).unwrap();
    let seen = app.sheet(&tale, &fox).unwrap().file;
    let mut changed = draft();
    changed.sheets[0].1 = image("another fox");
    app.import(changed).unwrap();
    assert_eq!(
        app.approve(&tale, &fox, &seen).unwrap_err(),
        AppError::SheetReplaced(fox.clone())
    );
    let now = app.sheet(&tale, &fox).unwrap();
    assert!(!now.approved && now.file != seen);
    assert!(app.plan(&tale, 1, Selection::Missing).is_err());
    assert!(painter.requests().is_empty());

    app.approve(&tale, &fox, &now.file).unwrap();
    assert!(app.sheet(&tale, &fox).unwrap().approved);
    assert!(matches!(
        app.approve(&tale, &slug("owl"), &seen),
        Err(AppError::NotFound(_))
    ));
}

#[test]
fn a_key_is_kept_and_a_bad_one_changes_nothing() {
    let (app, _) = app(PretendPainter::default());
    let acme = Provider::parse("acme").unwrap();
    app.keep(&acme, "first").unwrap();
    app.keep(&acme, " second\n").unwrap();
    let error = app.keep(&acme, "not a key").unwrap_err();
    assert!(!error.to_string().contains("not a key"), "{error}");
    assert_eq!(app.keys.load(&acme).unwrap().unwrap().reveal(), "second");
}

#[test]
fn a_later_session_can_use_earlier_characters() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    let mut next = draft();
    next.story.subjects.clear();
    next.sheets.clear();
    next.session = 2;
    app.import(next).unwrap();
    let plan = app.plan(&tale, 2, Selection::Missing).unwrap();
    assert_eq!(numbers(&plan.scenes), [1, 2, 3]);
}

/// The prompt and file of the picture each scene shows, by its moment.
fn shown(app: &UseCases) -> Vec<(u32, String, Option<String>)> {
    let state = app.scenes(&slug("tale"), 1).unwrap();
    let scenes = state.scenes.into_iter().map(|s| {
        let chosen = s.attempts.into_iter().find(|a| a.chosen);
        (s.scene.number, s.scene.moment, chosen.map(|a| a.prompt))
    });
    scenes.collect()
}

#[test]
fn scenes_put_in_the_middle_or_moved_take_no_picture_from_another() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    for scene in 1..=3 {
        draw(&app, scene).unwrap();
    }
    draw(&app, 2).unwrap();
    app.choose(&tale, 1, &at(2), 1).unwrap();
    let before = app.library.attempts(&tale, 1).unwrap();

    // The last scene first, and a new one between each of the old ones.
    let mut changed = draft();
    let new = |moment: &str| WrittenScene {
        moment: moment.into(),
        cue: format!("{moment}!"),
        ..draft().scenes.remove(0)
    };
    changed.scenes.rotate_right(1);
    changed.scenes.insert(1, new("eats"));
    changed.scenes.insert(3, new("drinks"));
    let told = app.import(changed).unwrap();
    assert_eq!(numbers(&told.added), [2, 4]);
    assert!(told.removed.is_empty());

    let state = shown(&app);
    let moments: Vec<_> = state.iter().map(|(_, moment, _)| moment.as_str()).collect();
    assert_eq!(moments, ["sleeps", "eats", "wakes", "drinks", "runs"]);
    for (number, moment, prompt) in state {
        match prompt {
            None => assert!([2, 4].contains(&number)),
            Some(prompt) => assert!(prompt.contains(&format!(": {moment}\n")), "{prompt}"),
        }
    }
    assert_eq!(app.library.attempts(&tale, 1).unwrap(), before);
    let plan = app.plan(&tale, 1, Selection::Missing).unwrap();
    assert_eq!(numbers(&plan.scenes), [2, 4]);
    assert!(plan.outdated.is_empty());

    // The id still means the same scene, and the number means the new place.
    assert_eq!(app.choose(&tale, 1, &at(5), 2).unwrap().id, id("cue-2"));
    let by_id = SceneRef::Id(id("cue-2"));
    assert_eq!(app.choose(&tale, 1, &by_id, 1).unwrap().number, 5);
}

#[test]
fn a_scene_taken_out_keeps_its_pictures_and_gets_them_back() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    for scene in 1..=3 {
        draw(&app, scene).unwrap();
    }
    let attempts = app.library.attempts(&tale, 1).unwrap();
    let mut without = draft();
    without.scenes.remove(1);
    let told = app.import(without).unwrap();
    assert_eq!(told.removed, [id("cue-2")]);
    assert_eq!(app.make(&tale, 1, PRINT).unwrap().pages, 2);
    assert_eq!(
        app.scenes(&tale, 1).unwrap().removed[0].moment,
        "runs".to_owned()
    );
    assert_eq!(app.library.attempts(&tale, 1).unwrap(), attempts);
    for attempt in &attempts {
        app.pictures.load(&attempt.file).unwrap();
    }
    assert!(app.choose(&tale, 1, &SceneRef::Id(id("cue-2")), 1).is_err());

    app.import(draft()).unwrap();
    assert!(app.scenes(&tale, 1).unwrap().removed.is_empty());
    let plan = app.plan(&tale, 1, Selection::Missing).unwrap();
    assert!(plan.scenes.is_empty() && plan.outdated.is_empty());
}

#[test]
fn an_unclear_story_changes_nothing() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    draw(&app, 2).unwrap();
    let before = app.scenes(&tale, 1).unwrap();
    let mut changed = draft();
    changed.story.title = "Another title".into();
    changed.scenes[1].moment = "jumps".into();
    changed.scenes[1].cue = "hop".into();
    let error = app.import(changed.clone()).unwrap_err();
    assert!(
        matches!(&error, AppError::Rule(DomainError::UnclearScenes { scenes, .. }) if scenes == &[2])
    );
    assert!(error.to_string().contains("id = \"cue-2\""), "{error}");
    assert_eq!(app.scenes(&tale, 1).unwrap(), before);

    changed.scenes[1].id = Some(id("cue-2"));
    app.import(changed).unwrap();
    let plan = app.plan(&tale, 1, Selection::Missing).unwrap();
    assert_eq!(numbers(&plan.outdated), [2]);
}

#[test]
fn ids_written_into_the_file_later_keep_the_pictures() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    let drawn = draw(&app, 2).unwrap().attempt;
    let mut named = draft();
    named.scenes[1].id = Some(id("the-run"));
    let told = app.import(named).unwrap();
    assert!(told.added.is_empty() && told.removed.is_empty());
    let state = app.scenes(&tale, 1).unwrap();
    assert_eq!(state.scenes[1].scene.id, id("the-run"));
    assert_eq!(state.scenes[1].attempts[0].file, drawn.file);
}

#[test]
fn the_words_go_in_the_booklet_and_never_make_a_picture_outdated() {
    let (app, painter) = app(PretendPainter::default());
    let tale = ready(&app);
    for scene in 1..=3 {
        draw(&app, scene).unwrap();
    }
    let mut told = draft();
    told.scenes[0].text = Some("Once.\n\n> la la\n\nTwice.".into());
    told.scenes[1].text = Some("  \n".into());
    app.import(told).unwrap();

    let make = |edition, words| {
        let order = BookletOrder { edition, words };
        app.make(&tale, 1, order).unwrap()
    };
    let booklet = make(Edition::Screen, true);
    assert!(booklet.document.starts_with("screen: Tale 1\n"));
    assert_eq!(booklet.document.matches("3 blocks of words").count(), 1);
    assert_eq!(booklet.document.matches("blocks of words").count(), 1);
    assert!(booklet.outdated.is_empty());
    assert!(
        !make(Edition::Print, false)
            .document
            .contains("blocks of words")
    );
    draw(&app, 1).unwrap();
    assert!(!painter.requests()[3].prompt.contains("la la"));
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
    approve(&app);
    draw(&app, 1).unwrap();
    let sent = &painter.requests()[0].sheets[0];
    assert_eq!(sent.bytes.len(), painter.sheet_limit().bytes);

    let sheet = app.library.sheets(&tale).unwrap().remove(0);
    assert!(sheet.approved);
    assert!(app.pictures.load(&sheet.file).unwrap() == heavy.sheets[0].1);
    assert!(app.import(heavy).unwrap().unapproved.is_empty());
}

#[test]
fn a_sheet_that_cannot_be_opened_is_never_sent() {
    let (app, painter) = app(PretendPainter::default());
    let mut bad = draft();
    bad.sheets[0].1 = image("broken");
    app.import(bad).unwrap();
    approve(&app);
    let error = draw(&app, 1).unwrap_err().to_string();
    assert!(error.contains("sheet for fox"), "{error}");
    assert!(error.contains("Nothing was sent"), "{error}");
    assert!(painter.requests().is_empty());
}

#[test]
fn booklets_get_smaller_copies_and_a_smaller_one_for_a_screen() {
    let (app, _) = app(PretendPainter::default());
    let tale = ready(&app);
    let big = png(3_000_000);
    for scene in 1..=3 {
        let picture = match scene {
            3 => b"\x89PNG\r\n\x1a\n broken".to_vec(),
            _ => big.bytes.clone(),
        };
        app.accept(&tale, 1, &at(scene), picture).unwrap();
    }
    let sizes = |edition| {
        let order = BookletOrder {
            edition,
            words: true,
        };
        app.make(&tale, 1, order).unwrap().document
    };
    assert!(sizes(Edition::Print).contains("1 cue 1, 1500000 bytes"));
    assert!(sizes(Edition::Screen).contains("1 cue 1, 400000 bytes"));
    // One that cannot be shrunk still goes in.
    assert!(sizes(Edition::Screen).contains("3 cue 3, 15 bytes"));
    let saved = app.library.attempts(&tale, 1).unwrap().remove(0);
    assert!(app.pictures.load(&saved.file).unwrap() == big);
}
