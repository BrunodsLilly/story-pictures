//! Tests that every adapter of a port must pass, fake or real.

mod thinker;

use domain::{
    ApiKey, Audience, Cost, Image, ImageFormat, NewAttempt, PictureName, Provider, RemovedScene,
    Scene, SceneId, Session, Sheet, Slug, Story, Subject, SubjectKind,
};

use crate::driven::{ChoiceStore, KeyStore, Library, PictureStore, SavedChoices};

pub use thinker::{Reply, thinker};

fn slug(text: &str) -> Slug {
    Slug::parse(text).unwrap()
}

fn subject(name: &str, description: &str) -> Subject {
    Subject {
        slug: slug(name),
        name: name.to_uppercase(),
        kind: SubjectKind::Character,
        description: description.into(),
    }
}

fn id(text: &str) -> SceneId {
    SceneId::parse(text).unwrap()
}

fn scene(name: &str, number: u32, subjects: &[&str]) -> Scene {
    Scene {
        id: id(name),
        number,
        moment: format!("moment {number}"),
        cue: "a “cue” with 'quotes'".into(),
        page: (number == 1).then_some(12),
        subjects: subjects.iter().map(|s| slug(s)).collect(),
        text: (number == 2).then(|| "Two\n\n> *lines* & 'more'\n".into()),
    }
}

/// Never run this on a store that holds real keys: it replaces them.
pub fn key_store(keys: &dyn KeyStore) {
    let provider = |name: &str| Provider::parse(name).unwrap();
    let key = |text: &str| ApiKey::parse(text).unwrap();
    let (one, other) = (provider("acme"), provider("zenith"));
    assert!(keys.load(&one).unwrap().is_none());
    keys.save(&one, &key("first")).unwrap();
    assert!(keys.load(&other).unwrap().is_none());
    keys.save(&other, &key("theirs")).unwrap();
    keys.save(&one, &key("second")).unwrap();
    assert!(keys.load(&one).unwrap() == Some(key("second")));
    assert!(keys.load(&other).unwrap() == Some(key("theirs")));
}

pub fn choice_store(store: &dyn ChoiceStore) {
    let choices = |painter: Option<&str>, thinker: Option<&str>| SavedChoices {
        painter: painter.map(str::to_owned),
        thinker: thinker.map(str::to_owned),
    };
    assert_eq!(store.load().unwrap(), choices(None, None));
    for saved in [
        choices(Some("acme"), Some("zenith")),
        choices(None, Some("a \"b\"\n")),
        choices(Some("zenith"), None),
        choices(None, None),
    ] {
        store.save(&saved).unwrap();
        assert_eq!(store.load().unwrap(), saved);
    }
}

pub fn library(library: &dyn Library) {
    let fox = slug("fox-tale");
    assert_eq!(library.story(&fox).unwrap(), None);
    assert_eq!(library.session(&fox, 1).unwrap(), None);
    assert!(library.sheets(&fox).unwrap().is_empty());
    assert!(library.attempts(&fox, 1).unwrap().is_empty());

    let mut story = Story {
        slug: fox.clone(),
        title: "Fox".into(),
        style: "ink".into(),
        subjects: vec![subject("owl", "grey"), subject("fox", "red")],
    };
    library.save_story(&story).unwrap();
    assert_eq!(library.story(&fox).unwrap().as_ref(), Some(&story));
    story.title = "The Fox".into();
    story.subjects[1].description = "very red".into();
    story.subjects.push(subject("bat", "small"));
    library.save_story(&story).unwrap();
    assert_eq!(library.story(&fox).unwrap().as_ref(), Some(&story));

    let mut session = Session {
        number: 1,
        audience: Audience::Toddler,
        scenes: vec![
            scene("wake", 1, &["owl", "fox"]),
            scene("run", 2, &["fox"]),
            scene("rest", 3, &[]),
        ],
        removed: vec![],
    };
    library.save_session(&fox, &session, &[]).unwrap();
    assert_eq!(library.session(&fox, 1).unwrap().as_ref(), Some(&session));
    assert_eq!(library.session(&fox, 2).unwrap(), None);
    session.audience = Audience::Child;
    library.save_session(&fox, &session, &[]).unwrap();
    assert_eq!(library.session(&fox, 1).unwrap().as_ref(), Some(&session));

    let mut sheet = Sheet {
        subject: slug("fox"),
        file: PictureName::parse("fox/a.png").unwrap(),
        approved: false,
    };
    library.save_sheet(&fox, &sheet).unwrap();
    let approve = |subject, file| {
        let file = PictureName::parse(file).unwrap();
        library.approve_sheet(&fox, &slug(subject), &file).unwrap()
    };
    assert!(!approve("fox", "fox/b.png"));
    assert!(!approve("owl", "fox/a.png"));
    assert_eq!(library.sheets(&fox).unwrap(), [sheet.clone()]);
    assert!(approve("fox", "fox/a.png"));
    sheet.approved = true;
    assert_eq!(library.sheets(&fox).unwrap(), [sheet.clone()]);
    sheet.file = PictureName::parse("fox/b.png").unwrap();
    sheet.approved = false;
    library.save_sheet(&fox, &sheet).unwrap();
    assert!(!approve("fox", "fox/a.png"));
    assert_eq!(library.sheets(&fox).unwrap(), [sheet]);

    let attempt = |scene| NewAttempt {
        scene: id(scene),
        file: PictureName::parse("fox/s.png").unwrap(),
        model: "m".into(),
        prompt: "p".into(),
        cost: Cost::micros(50_400),
    };
    let first = library.add_attempt(&fox, 1, attempt("run")).unwrap();
    assert_eq!((first.number, first.chosen), (1, true));
    let add = |scene| library.add_attempt(&fox, 1, attempt(scene)).unwrap().number;
    assert_eq!((add("run"), add("wake")), (2, 1));
    let attempts = || -> Vec<(String, u32, bool)> {
        let all = library.attempts(&fox, 1).unwrap();
        let brief = |a: &domain::Attempt| (a.scene.to_string(), a.number, a.chosen);
        all.iter().map(brief).collect()
    };
    let is = |scene: &str, number, chosen| (scene.to_owned(), number, chosen);
    let wake = is("wake", 1, true);
    let second = [is("run", 1, false), is("run", 2, true), wake.clone()];
    let first = [is("run", 1, true), is("run", 2, false), wake];
    assert_eq!(attempts(), second);
    assert!(library.choose(&fox, 1, &id("run"), 1).unwrap());
    assert_eq!(attempts(), first);
    assert!(!library.choose(&fox, 1, &id("run"), 9).unwrap());
    assert_eq!(attempts(), first);

    // Moving, adding and taking out scenes leaves every attempt where it is.
    session.scenes = vec![
        scene("rest", 1, &["fox", "owl"]),
        scene("eat", 2, &[]),
        scene("wake", 3, &[]),
    ];
    session.removed = vec![RemovedScene {
        id: id("run"),
        moment: "it runs".into(),
        cue: "go".into(),
    }];
    library.save_session(&fox, &session, &[]).unwrap();
    assert_eq!(library.session(&fox, 1).unwrap().as_ref(), Some(&session));
    assert_eq!(attempts(), first);

    // A renamed scene takes its attempts along.
    session.scenes = vec![scene("dash", 1, &["fox"])];
    session.removed.clear();
    let renamed = [(id("run"), id("dash"))];
    library.save_session(&fox, &session, &renamed).unwrap();
    assert_eq!(library.session(&fox, 1).unwrap(), Some(session));
    let dashes = [
        is("dash", 1, true),
        is("dash", 2, false),
        is("wake", 1, true),
    ];
    assert_eq!(attempts(), dashes);
}

pub fn picture_store(store: &dyn PictureStore) {
    let image = |text: &str| Image {
        format: ImageFormat::Svg,
        bytes: text.as_bytes().to_vec(),
    };
    let (one, two) = (image("<svg>1</svg>"), image("<svg>2</svg>"));
    let first = store.save("fox/s01/scene-01", &one).unwrap();
    let second = store.save("fox/s01/scene-01", &two).unwrap();
    assert_eq!(first.as_str(), "fox/s01/scene-01.svg");
    assert_ne!(first, second);
    assert_eq!(store.load(&first).unwrap(), one);
    assert_eq!(store.load(&second).unwrap(), two);
    assert!(store.load(&PictureName::parse("no.svg").unwrap()).is_err());
    assert!(store.save("../out", &one).is_err());
}
