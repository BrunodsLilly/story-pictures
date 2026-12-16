use crate::{DomainError, Scene, Sheet, Story, Subject, SubjectKind};

/// The image model keeps at most this many characters consistent in one picture.
pub const MAX_CHARACTERS: usize = 4;
/// The most reference pictures one request may carry.
pub const MAX_SHEETS: usize = 14;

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
    let characters = members
        .iter()
        .filter(|m| m.subject.kind == SubjectKind::Character)
        .count();
    if characters > MAX_CHARACTERS {
        return Err(DomainError::TooManyCharacters {
            scene: n,
            count: characters,
        });
    }
    let count = members.iter().filter(|m| m.sheet.is_some()).count();
    if count > MAX_SHEETS {
        return Err(DomainError::TooManySheets { scene: n, count });
    }
    Ok(members)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PictureName, Slug};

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
            number: 1,
            moment: "m".into(),
            cue: "c".into(),
            page: None,
            subjects: subjects.iter().map(|s| slug(s)).collect(),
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
}
