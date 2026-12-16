//! Tests that every adapter of a port must pass, fake or real.

use domain::{
    Cost, Image, ImageFormat, NewAttempt, PictureName, Scene, Session, Sheet, Slug, Story, Subject,
    SubjectKind,
};

use crate::driven::{Library, PictureStore};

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

fn scene(number: u32, subjects: &[&str]) -> Scene {
    Scene {
        number,
        moment: format!("moment {number}"),
        cue: "a “cue” with 'quotes'".into(),
        page: (number == 1).then_some(12),
        subjects: subjects.iter().map(|s| slug(s)).collect(),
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
        scenes: vec![scene(1, &["owl", "fox"]), scene(2, &["fox"]), scene(3, &[])],
    };
    library.save_session(&fox, &session).unwrap();
    assert_eq!(library.session(&fox, 1).unwrap().as_ref(), Some(&session));
    assert_eq!(library.session(&fox, 2).unwrap(), None);

    let mut sheet = Sheet {
        subject: slug("fox"),
        file: PictureName::parse("fox/a.png").unwrap(),
        approved: false,
    };
    library.save_sheet(&fox, &sheet).unwrap();
    sheet.approved = true;
    library.save_sheet(&fox, &sheet).unwrap();
    assert_eq!(library.sheets(&fox).unwrap(), vec![sheet]);

    let attempt = |scene| NewAttempt {
        scene,
        file: PictureName::parse("fox/s.png").unwrap(),
        model: "m".into(),
        prompt: "p".into(),
        cost: Cost::micros(50_400),
    };
    let first = library.add_attempt(&fox, 1, attempt(2)).unwrap();
    assert_eq!((first.number, first.chosen), (1, true));
    assert_eq!(library.add_attempt(&fox, 1, attempt(2)).unwrap().number, 2);
    assert_eq!(library.add_attempt(&fox, 1, attempt(1)).unwrap().number, 1);
    let chosen = || -> Vec<(u32, u32, bool)> {
        let all = library.attempts(&fox, 1).unwrap();
        all.iter().map(|a| (a.scene, a.number, a.chosen)).collect()
    };
    assert_eq!(chosen(), [(1, 1, true), (2, 1, false), (2, 2, true)]);
    assert!(library.choose(&fox, 1, 2, 1).unwrap());
    assert_eq!(chosen(), [(1, 1, true), (2, 1, true), (2, 2, false)]);
    assert!(!library.choose(&fox, 1, 2, 9).unwrap());
    assert_eq!(chosen(), [(1, 1, true), (2, 1, true), (2, 2, false)]);

    session.scenes.pop();
    session.scenes[0].moment = "changed".into();
    library.save_session(&fox, &session).unwrap();
    assert_eq!(library.session(&fox, 1).unwrap(), Some(session));
    assert_eq!(library.attempts(&fox, 1).unwrap().len(), 3);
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
