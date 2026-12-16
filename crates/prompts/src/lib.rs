//! Builds prompts from the story's fixed descriptions, word for word.

use domain::{CastMember, Scene, Story};

/// The order of `cast` is the order in which sheets must be attached.
pub fn scene_prompt(story: &Story, scene: &Scene, cast: &[CastMember<'_>]) -> String {
    let mut out = format!("Draw one picture: {}\n", scene.moment.trim());
    if cast.iter().any(|m| m.sheet.is_some()) {
        out.push_str(
            "\nUse the attached reference sheets exactly. Keep every face, body shape, \
             piece of clothing and color the same as in its sheet.\n",
        );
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
    out.push_str(
        "\nShow each character only once. Add no text or lettering.\n\
         Make it friendly and not scary for a small child.\n",
    );
    out.push_str(&format!("Style: {}\n", story.style.trim()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{PictureName, Sheet, Slug, Subject, SubjectKind};

    #[test]
    fn descriptions_are_verbatim_and_sheets_are_numbered_in_order() {
        let subject = |slug: &str, name: &str, description: &str| Subject {
            slug: Slug::parse(slug).unwrap(),
            name: name.into(),
            kind: SubjectKind::Character,
            description: description.into(),
        };
        let story = Story {
            slug: Slug::parse("fox").unwrap(),
            title: "Fox".into(),
            style: "soft watercolor".into(),
            subjects: vec![],
        };
        let scene = Scene {
            number: 1,
            moment: "the fox waves at the owl".into(),
            cue: "hello".into(),
            page: None,
            subjects: vec![],
        };
        let (fox, wood, owl) = (
            subject("fox", "Fox", "a red fox, one white ear"),
            subject("wood", "The wood", "tall birches"),
            subject("owl", "Owl", "a round grey owl"),
        );
        let sheet = Sheet {
            subject: fox.slug.clone(),
            file: PictureName::parse("f.png").unwrap(),
            approved: true,
        };
        let with = |subject, sheet| CastMember { subject, sheet };
        let prompt = scene_prompt(
            &story,
            &scene,
            &[
                with(&fox, Some(&sheet)),
                with(&wood, None),
                with(&owl, Some(&sheet)),
            ],
        );
        assert!(prompt.contains("Attached picture 1 is Fox: a red fox, one white ear\n"));
        assert!(prompt.contains("- The wood: tall birches\n"));
        assert!(prompt.contains("Attached picture 2 is Owl: a round grey owl\n"));
        assert!(prompt.ends_with("Style: soft watercolor\n"));
    }
}
