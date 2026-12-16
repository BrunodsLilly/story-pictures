use crate::{DomainError, Scene, Sheet, Story, Subject, SubjectKind};

/// The image model keeps at most this many characters consistent in one picture.
pub const MAX_CHARACTERS: usize = 4;
/// The same limit for places and things, counted by sheet: one that goes by its
/// description alone is free. Together these are the model's 14 pictures.
pub const MAX_OBJECT_SHEETS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CastMember<'a> {
    pub subject: &'a Subject,
    pub sheet: Option<&'a Sheet>,
}

/// Who and what is in a scene, ready to draw. Characters must have a sheet. A
/// place or thing may go by its description alone, but a sheet that exists must
/// be approved.
pub fn cast<'a>(
    story: &'a Story,
    scene: &Scene,
    sheets: &'a [Sheet],
) -> Result<Vec<CastMember<'a>>, DomainError> {
    let n = scene.number;
    let mut members = Vec::with_capacity(scene.subjects.len());
    for slug in &scene.subjects {
        let subject = story
            .subject(slug)
            .ok_or_else(|| DomainError::UnknownSubject {
                scene: n,
                subject: slug.clone(),
            })?;
        let sheet = sheets.iter().find(|s| &s.subject == slug);
        match sheet {
            Some(sheet) if !sheet.approved => {
                return Err(DomainError::UnapprovedSheet {
                    scene: n,
                    subject: slug.clone(),
                });
            }
            None if subject.kind == SubjectKind::Character => {
                return Err(DomainError::MissingSheet {
                    scene: n,
                    subject: slug.clone(),
                });
            }
            _ => members.push(CastMember { subject, sheet }),
        }
    }
    // Every character has a sheet by now.
    let sheets = members.iter().filter(|m| m.sheet.is_some()).count();
    let characters = members
        .iter()
        .filter(|m| m.subject.kind == SubjectKind::Character)
        .count();
    within(n, characters, sheets - characters)?;
    Ok(members)
}

/// Whether the scene can be drawn even if everyone and everything in it gets a
/// sheet.
pub fn fits(story: &Story, scene: &Scene) -> Result<(), DomainError> {
    let subjects = scene.subjects.iter().filter_map(|slug| story.subject(slug));
    let (characters, objects): (Vec<_>, Vec<_>) =
        subjects.partition(|s| s.kind == SubjectKind::Character);
    within(scene.number, characters.len(), objects.len())
}

fn within(scene: u32, characters: usize, objects: usize) -> Result<(), DomainError> {
    if characters > MAX_CHARACTERS {
        return Err(DomainError::TooManyCharacters {
            scene,
            count: characters,
        });
    }
    if objects > MAX_OBJECT_SHEETS {
        return Err(DomainError::TooManyObjectSheets {
            scene,
            count: objects,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PictureName, SceneId, Slug};

    fn slug(s: &str) -> Slug {
        Slug::parse(s).unwrap()
    }

    fn story(characters: usize) -> Story {
        let mut subjects: Vec<Subject> = (0..characters)
            .map(|i| Subject {
                slug: slug(&format!("c{i}")),
                name: format!("C{i}"),
                kind: SubjectKind::Character,
                description: "someone".into(),
            })
            .collect();
        subjects.push(Subject {
            slug: slug("hill"),
            name: "Hill".into(),
            kind: SubjectKind::Place,
            description: "green".into(),
        });
        Story {
            slug: slug("s"),
            title: "S".into(),
            style: "ink".into(),
            subjects,
        }
    }

    fn scene(subjects: &[&str]) -> Scene {
        Scene {
            id: SceneId::parse("a").unwrap(),
            number: 1,
            moment: "m".into(),
            cue: "c".into(),
            page: None,
            subjects: subjects.iter().map(|s| slug(s)).collect(),
            text: None,
        }
    }

    fn sheet(subject: &str, approved: bool) -> Sheet {
        Sheet {
            subject: slug(subject),
            file: PictureName::parse("a.png").unwrap(),
            approved,
        }
    }

    #[test]
    fn characters_need_an_approved_sheet() {
        let story = story(1);
        assert!(matches!(
            cast(&story, &scene(&["c0"]), &[]),
            Err(DomainError::MissingSheet { .. })
        ));
        assert!(matches!(
            cast(&story, &scene(&["c0"]), &[sheet("c0", false)]),
            Err(DomainError::UnapprovedSheet { .. })
        ));
        assert!(cast(&story, &scene(&["c0"]), &[sheet("c0", true)]).is_ok());
    }

    #[test]
    fn places_may_go_by_description_but_not_by_an_unapproved_sheet() {
        let story = story(0);
        assert!(cast(&story, &scene(&["hill"]), &[]).is_ok());
        assert!(cast(&story, &scene(&["hill"]), &[sheet("hill", false)]).is_err());
    }

    #[test]
    fn four_characters_fit_and_five_do_not() {
        let story = story(5);
        let sheets: Vec<_> = (0..5).map(|i| sheet(&format!("c{i}"), true)).collect();
        assert!(cast(&story, &scene(&["c0", "c1", "c2", "c3", "hill"]), &sheets).is_ok());
        assert_eq!(
            cast(&story, &scene(&["c0", "c1", "c2", "c3", "c4"]), &sheets),
            Err(DomainError::TooManyCharacters { scene: 1, count: 5 })
        );
    }

    #[test]
    fn places_and_things_have_their_own_limit() {
        let mut story = story(4);
        let mut names: Vec<String> = (0..4).map(|i| format!("c{i}")).collect();
        for i in 0..11 {
            names.push(format!("t{i}"));
            story.subjects.push(Subject {
                slug: slug(&format!("t{i}")),
                name: format!("T{i}"),
                kind: SubjectKind::Thing,
                description: "something".into(),
            });
        }
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let sheets: Vec<_> = names.iter().map(|n| sheet(n, true)).collect();
        assert!(cast(&story, &scene(&names[..14]), &sheets).is_ok());
        assert_eq!(
            cast(&story, &scene(&names[4..]), &sheets),
            Err(DomainError::TooManyObjectSheets {
                scene: 1,
                count: 11
            })
        );
        // The eleventh may still come along without a sheet.
        assert!(cast(&story, &scene(&names), &sheets[..14]).is_ok());
        assert!(fits(&story, &scene(&names[..14])).is_ok());
        assert!(fits(&story, &scene(&names)).is_err());
    }
}
