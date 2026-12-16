//! Builds prompts from the story's fixed descriptions, word for word.

use domain::{CastMember, Scene, Story, Subject, SubjectKind};

/// The sentences around the user's own words.
struct Wording {
    /// Before the cast, when anyone or anything in it has a sheet.
    sheets: &'static str,
    /// After the cast, when it has a character.
    characters: &'static str,
    always: &'static str,
}

const CURRENT: Wording = Wording {
    sheets: "\nUse each attached reference sheet only for what its subject looks like. \
             Keep every face, body shape, piece of clothing and color the same as in its sheet.\n",
    characters: "\nTake poses and expressions from the scene, never from the stiff sheets. \
                 Show each character taking part in the moment, with a new, natural pose and \
                 clear feelings that fit it, whether lively or calm. The scene's own words come \
                 first. Show each character only once.\n",
    always: "\nAdd no text or lettering. Make it friendly and not scary for a small child.\n",
};

/// Wordings that saved pictures were made with. To change `CURRENT`, first copy
/// it here, and never edit one that is here: its pictures would be reported as
/// outdated.
const EARLIER: &[Wording] = &[Wording {
    sheets: "\nUse the attached reference sheets exactly. Keep every face, body shape, \
             piece of clothing and color the same as in its sheet.\n",
    characters: "",
    always: "\nShow each character only once. Add no text or lettering.\n\
             Make it friendly and not scary for a small child.\n",
}];

/// One picture that fixes what a subject looks like, for scenes to be drawn from.
pub fn sheet_prompt(story: &Story, subject: &Subject) -> String {
    let name = subject.name.trim();
    let (views, same) = match subject.kind {
        SubjectKind::Character => (
            format!(
                "Draw a character reference sheet of {name}: the same character three times on a \
                 plain cream background, in front view, in side view, and in full body walking."
            ),
            "Same face, body shape, clothes and colors in all three views. Show the whole \
             character each time, and nobody else.",
        ),
        SubjectKind::Place => (
            format!(
                "Draw a setting reference sheet of {name}: three views of the same place, with no \
                 people and no animals. Show all of it, then two of its parts from closer by."
            ),
            "Same shapes, materials and colors in all three views.",
        ),
        SubjectKind::Thing => (
            format!(
                "Draw a reference sheet of {name}: the same thing three times on a plain cream \
                 background, from the front, from the side, and from above at an angle."
            ),
            "Same shape, materials and colors in all three views. Show nobody and nothing else.",
        ),
    };
    format!(
        "{views}\n{name}: {}\n{same} Add no text or lettering. \
         Make it friendly and not scary for a small child.\nStyle: {}\n",
        subject.description.trim(),
        story.style.trim()
    )
}

/// The order of `cast` is the order in which sheets must be attached.
pub fn scene_prompt(story: &Story, scene: &Scene, cast: &[CastMember<'_>]) -> String {
    worded(&CURRENT, story, scene, cast)
}

/// Whether a saved prompt says the same about the scene, its cast and the style
/// as a new one would, in the current wording or an earlier one.
pub fn same_words(saved: &str, story: &Story, scene: &Scene, cast: &[CastMember<'_>]) -> bool {
    std::iter::once(&CURRENT)
        .chain(EARLIER)
        .any(|wording| worded(wording, story, scene, cast) == saved)
}

fn worded(wording: &Wording, story: &Story, scene: &Scene, cast: &[CastMember<'_>]) -> String {
    let mut out = format!("Draw one picture: {}\n", scene.moment.trim());
    if cast.iter().any(|m| m.sheet.is_some()) {
        out.push_str(wording.sheets);
    }
    let mut attached = 0;
    for member in cast {
        let subject = member.subject;
        let description = subject.description.trim();
        if member.sheet.is_some() {
            attached += 1;
            out.push_str(&format!(
                "- Attached picture {attached} is {}: {description}\n",
                subject.name
            ));
        } else {
            out.push_str(&format!("- {}: {description}\n", subject.name));
        }
    }
    if cast
        .iter()
        .any(|m| m.subject.kind == SubjectKind::Character)
    {
        out.push_str(wording.characters);
    }
    out.push_str(wording.always);
    out.push_str(&format!("Style: {}\n", story.style.trim()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{PictureName, SceneId, Sheet, Slug, Subject};

    fn subject(slug: &str, name: &str, kind: SubjectKind, description: &str) -> Subject {
        Subject {
            slug: Slug::parse(slug).unwrap(),
            name: name.into(),
            kind,
            description: description.into(),
        }
    }

    /// Fox and Owl have sheets, and the wood between them has none.
    fn check(test: impl Fn(&Story, &Scene, &[CastMember<'_>])) {
        let story = Story {
            slug: Slug::parse("fox").unwrap(),
            title: "Fox".into(),
            style: "soft watercolor".into(),
            subjects: vec![],
        };
        let scene = Scene {
            id: SceneId::parse("wave").unwrap(),
            number: 1,
            moment: "the fox waves at the owl".into(),
            cue: "hello".into(),
            page: None,
            subjects: vec![],
            text: None,
        };
        let character = SubjectKind::Character;
        let fox = subject("fox", "Fox", character, "a red fox, one white ear");
        let wood = subject("wood", "The wood", SubjectKind::Place, "tall birches");
        let owl = subject("owl", "Owl", character, "a round grey owl");
        let sheet = Sheet {
            subject: fox.slug.clone(),
            file: PictureName::parse("f.png").unwrap(),
            approved: true,
        };
        let with = |subject, sheet| CastMember { subject, sheet };
        test(
            &story,
            &scene,
            &[
                with(&fox, Some(&sheet)),
                with(&wood, None),
                with(&owl, Some(&sheet)),
            ],
        );
    }

    #[test]
    fn descriptions_are_verbatim_and_sheets_are_numbered_in_order() {
        check(|story, scene, cast| {
            let prompt = scene_prompt(story, scene, cast);
            assert!(prompt.starts_with("Draw one picture: the fox waves at the owl\n"));
            assert!(prompt.contains("Attached picture 1 is Fox: a red fox, one white ear\n"));
            assert!(prompt.contains("- The wood: tall birches\n"));
            assert!(prompt.contains("Attached picture 2 is Owl: a round grey owl\n"));
            assert!(prompt.ends_with("Style: soft watercolor\n"));
        });
    }

    #[test]
    fn sheets_fix_looks_and_the_scene_gives_the_pose() {
        check(|story, scene, cast| {
            let prompt = scene_prompt(story, scene, cast);
            assert!(prompt.contains(CURRENT.sheets));
            assert!(prompt.contains(CURRENT.characters));
        });
    }

    #[test]
    fn a_scene_with_only_a_place_says_nothing_about_sheets_or_characters() {
        check(|story, scene, cast| {
            assert_eq!(
                scene_prompt(story, scene, &cast[1..2]),
                "Draw one picture: the fox waves at the owl\n\
                 - The wood: tall birches\n\
                 \nAdd no text or lettering. Make it friendly and not scary for a small child.\n\
                 Style: soft watercolor\n"
            );
        });
    }

    /// Written out in full, so that an edit to an earlier wording fails here.
    const FIRST: &str = "Draw one picture: the fox waves at the owl\n\
        \nUse the attached reference sheets exactly. Keep every face, body shape, \
        piece of clothing and color the same as in its sheet.\n\
        - Attached picture 1 is Fox: a red fox, one white ear\n\
        - The wood: tall birches\n\
        - Attached picture 2 is Owl: a round grey owl\n\
        \nShow each character only once. Add no text or lettering.\n\
        Make it friendly and not scary for a small child.\n\
        Style: soft watercolor\n";

    #[test]
    fn only_the_users_words_make_a_saved_prompt_differ() {
        check(|story, scene, cast| {
            for saved in [FIRST, &scene_prompt(story, scene, cast)] {
                assert!(same_words(saved, story, scene, cast));

                // What is read aloud, and when, is not in the prompt.
                let mut retold = scene.clone();
                retold.cue = "goodbye".into();
                retold.text = Some("All of the words.".into());
                retold.number = 7;
                assert!(same_words(saved, story, &retold, cast));

                let mut restyled = story.clone();
                restyled.style = "ink".into();
                assert!(!same_words(saved, &restyled, scene, cast));

                let mut moved = scene.clone();
                moved.moment = "the fox sleeps".into();
                assert!(!same_words(saved, story, &moved, cast));

                let mut redescribed = cast[0].subject.clone();
                redescribed.description = "a blue fox".into();
                let mut recast = cast.to_vec();
                recast[0].subject = &redescribed;
                assert!(!same_words(saved, story, scene, &recast));
                assert!(!same_words(saved, story, scene, &cast[..2]));
            }
        });
    }

    #[test]
    fn a_sheet_shows_a_character_a_place_and_a_thing_each_in_its_own_way() {
        check(|story, _, _| {
            let prompt = |kind| sheet_prompt(story, &subject("x", "Oak Hill", kind, " tall, old "));
            for (kind, expected) in [
                (SubjectKind::Character, "the same character three times"),
                (SubjectKind::Place, "with no people and no animals"),
                (SubjectKind::Thing, "the same thing three times"),
            ] {
                let prompt = prompt(kind);
                assert!(prompt.contains(expected), "{prompt}");
                assert!(prompt.contains("\nOak Hill: tall, old\n"), "{prompt}");
                assert!(prompt.contains("no text or lettering"), "{prompt}");
                assert!(prompt.ends_with("Style: soft watercolor\n"), "{prompt}");
            }
        });
    }
}
