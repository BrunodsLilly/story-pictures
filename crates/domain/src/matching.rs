//! Finds each written scene among the saved ones, so that pictures stay with
//! their own scene when scenes are added, moved or taken out.

use std::collections::{HashMap, HashSet};

use crate::{DomainError, RemovedScene, Scene, SceneId, SceneName, Session, WrittenScene};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matched {
    pub session: Session,
    /// Scenes known until now by the first id and from now on by the second.
    pub renamed: Vec<(SceneId, SceneId)>,
    pub added: Vec<SceneName>,
    /// Scenes that had pictures and are now taken out.
    pub removed: Vec<SceneId>,
}

struct Saved<'a> {
    id: &'a SceneId,
    moment: &'a str,
    cue: &'a str,
    /// False if it was taken out before.
    present: bool,
}

/// What two scenes must share to be the same one, most telling first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Likeness {
    MomentAndCue,
    Moment,
    Cue,
}

/// A scene with a known id is that scene, whatever its words. Any other is
/// recognized by its moment and cue, or by either one if nothing else shares it.
///
/// Fails if a scene without an id might be one that has pictures, or a new one.
/// An id nobody knows settles that: the scene is new, unless it has the moment
/// of a saved scene that is otherwise gone. Then it is that scene, renamed.
pub fn match_scenes(
    saved: &Session,
    pictured: &HashSet<SceneId>,
    written: Vec<WrittenScene>,
) -> Result<Matched, DomainError> {
    let old = known(saved, pictured);
    let found = find(&old, &written)?;
    let gone: Vec<&Saved<'_>> = (0..)
        .zip(&old)
        .filter(|(i, s)| !found.contains(&Some(*i)) && pictured.contains(s.id))
        .map(|(_, s)| s)
        .collect();

    let unclear: Vec<u32> = (1..)
        .zip(written.iter().zip(&found))
        .filter(|(_, (scene, found))| scene.id.is_none() && found.is_none())
        .map(|(number, _)| number)
        .collect();
    let removed: Vec<SceneId> = gone
        .iter()
        .filter(|s| s.present)
        .map(|s| s.id.clone())
        .collect();
    if !unclear.is_empty() && !removed.is_empty() {
        return Err(DomainError::UnclearScenes {
            scenes: unclear,
            saved: removed,
        });
    }

    let mut used: HashSet<SceneId> = old.iter().map(|s| s.id.clone()).collect();
    used.extend(written.iter().filter_map(|s| s.id.clone()));
    let mut scenes = Vec::new();
    let mut renamed = Vec::new();
    let mut added = Vec::new();
    for (number, (scene, found)) in (1..).zip(written.into_iter().zip(found)) {
        let before = found.map(|i| old[i].id.clone());
        let id = match (&scene.id, &before) {
            (Some(id), _) | (None, Some(id)) => id.clone(),
            (None, None) => fresh(&scene.cue, &mut used),
        };
        match before {
            Some(before) if before != id => renamed.push((before, id.clone())),
            Some(_) => {}
            None => added.push(SceneName {
                number,
                id: id.clone(),
            }),
        }
        scenes.push(Scene {
            id,
            number,
            moment: scene.moment,
            cue: scene.cue,
            page: scene.page,
            subjects: scene.subjects,
            text: scene.text.filter(|t| !t.trim().is_empty()),
        });
    }
    Ok(Matched {
        session: Session {
            number: saved.number,
            audience: saved.audience,
            scenes,
            removed: gone
                .into_iter()
                .map(|s| RemovedScene {
                    id: s.id.clone(),
                    moment: s.moment.to_owned(),
                    cue: s.cue.to_owned(),
                })
                .collect(),
        },
        renamed,
        added,
        removed,
    })
}

/// Every scene the library knows, even one it only has pictures of.
fn known<'a>(saved: &'a Session, pictured: &'a HashSet<SceneId>) -> Vec<Saved<'a>> {
    let mut old: Vec<Saved<'a>> = Vec::new();
    old.extend(saved.scenes.iter().map(|s| Saved {
        id: &s.id,
        moment: &s.moment,
        cue: &s.cue,
        present: true,
    }));
    old.extend(saved.removed.iter().map(|s| Saved {
        id: &s.id,
        moment: &s.moment,
        cue: &s.cue,
        present: false,
    }));
    let mut others: Vec<&SceneId> = pictured
        .iter()
        .filter(|id| old.iter().all(|s| s.id != *id))
        .collect();
    others.sort();
    old.extend(others.into_iter().map(|id| Saved {
        id,
        moment: "",
        cue: "",
        present: false,
    }));
    old
}

/// For each written scene, where it is in `old`.
fn find(old: &[Saved<'_>], written: &[WrittenScene]) -> Result<Vec<Option<usize>>, DomainError> {
    let mut found = Vec::with_capacity(written.len());
    let mut ids = HashSet::new();
    for id in written.iter().map(|s| &s.id) {
        if let Some(id) = id
            && !ids.insert(id)
        {
            return Err(DomainError::Duplicate(format!("scene id {id}")));
        }
        found.push(old.iter().position(|s| Some(s.id) == id.as_ref()));
    }
    for likeness in [Likeness::MomentAndCue, Likeness::Moment, Likeness::Cue] {
        // A scene still in the session comes before one taken out earlier.
        for present in [true, false] {
            let mut alike: HashMap<Vec<&str>, (Vec<usize>, Vec<usize>)> = HashMap::new();
            for (i, scene) in written.iter().enumerate() {
                // A new id beside an old cue may well be a new scene.
                let may = scene.id.is_none() || likeness != Likeness::Cue;
                if found[i].is_none() && may {
                    let key = key(likeness, &scene.moment, &scene.cue);
                    alike.entry(key).or_default().0.push(i);
                }
            }
            for (i, scene) in old.iter().enumerate() {
                if scene.present == present && !found.contains(&Some(i)) {
                    let key = key(likeness, scene.moment, scene.cue);
                    alike.entry(key).or_default().1.push(i);
                }
            }
            for (new, old) in alike.into_values() {
                // Scenes with all the same words are told apart by their order.
                let twins = likeness == Likeness::MomentAndCue;
                if new.len() == old.len() && (new.len() == 1 || twins) {
                    for (new, old) in new.into_iter().zip(old) {
                        found[new] = Some(old);
                    }
                }
            }
        }
    }
    Ok(found)
}

/// The words to compare. How they are spaced does not matter.
fn key<'a>(likeness: Likeness, moment: &'a str, cue: &'a str) -> Vec<&'a str> {
    // No word holds a line break, so it can stand between the two.
    let (moment, between, cue) = match likeness {
        Likeness::MomentAndCue => (moment, "\n", cue),
        Likeness::Moment => (moment, "", ""),
        Likeness::Cue => ("", "", cue),
    };
    let words = moment.split_whitespace();
    words
        .chain([between])
        .chain(cue.split_whitespace())
        .collect()
}

/// An id nobody has yet, made from the first words of the cue.
fn fresh(cue: &str, used: &mut HashSet<SceneId>) -> SceneId {
    const WORDS: usize = 4;
    let cue = cue.to_lowercase().replace(['\'', '’'], "");
    let words: Vec<&str> = cue
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(WORDS)
        .collect();
    let base = words.join("-");
    let candidates = std::iter::once(base.clone())
        .chain((2..).map(|n| format!("{}-{n}", if base.is_empty() { "scene" } else { &base })));
    let id = candidates
        .filter_map(|text| SceneId::parse(&text).ok())
        .find(|id| !used.contains(id))
        .expect("some number is free");
    used.insert(id.clone());
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> SceneId {
        SceneId::parse(text).unwrap()
    }

    fn written(id: &str, moment: &str, cue: &str) -> WrittenScene {
        WrittenScene {
            id: (!id.is_empty()).then(|| SceneId::parse(id).unwrap()),
            moment: moment.into(),
            cue: cue.into(),
            page: None,
            subjects: vec![],
            text: None,
        }
    }

    /// Three scenes, written without ids. Those named have pictures.
    fn saved(pictured: &[&str]) -> (Session, HashSet<SceneId>) {
        let scenes = vec![
            written("", "wakes", "the sun"),
            written("", "runs", "go, go"),
            written("", "sleeps", "good night"),
        ];
        let matched = match_scenes(&Session::empty(1), &HashSet::new(), scenes).unwrap();
        (matched.session, pictured.iter().map(|p| id(p)).collect())
    }

    const ALL: &[&str] = &["the-sun", "go-go", "good-night"];

    fn ids(matched: &Matched) -> Vec<&str> {
        let scenes = matched.session.scenes.iter();
        scenes.map(|s| s.id.as_str()).collect()
    }

    #[test]
    fn new_scenes_are_named_after_their_cue() {
        let scenes = vec![
            written("", "a", "Don’t go, he said to her"),
            written("", "b", "don't go he said"),
            written("", "c", "1, 2!"),
            written("", "d", "さようなら"),
            written("", "e", "7"),
        ];
        let matched = match_scenes(&Session::empty(1), &HashSet::new(), scenes).unwrap();
        let names = [
            "dont-go-he-said",
            "dont-go-he-said-2",
            "1-2",
            "scene-2",
            "7-2",
        ];
        assert_eq!(ids(&matched), names);
        assert_eq!(matched.added.len(), 5);
    }

    #[test]
    fn scenes_can_be_added_moved_and_taken_out() {
        let (saved, pictured) = saved(ALL);
        let scenes = vec![
            written("", "sleeps", "good  night"),
            written("", "eats", "yum"),
            written("", "wakes", "the sun"),
            written("", "runs", "go, go"),
        ];
        let matched = match_scenes(&saved, &pictured, scenes).unwrap();
        assert_eq!(ids(&matched), ["good-night", "yum", "the-sun", "go-go"]);
        let numbers: Vec<_> = matched.session.scenes.iter().map(|s| s.number).collect();
        assert_eq!(numbers, [1, 2, 3, 4]);
        assert_eq!(matched.added.len(), 1);
        assert_eq!(matched.added[0].to_string(), "scene 2 (yum)");
        assert!(matched.removed.is_empty() && matched.renamed.is_empty());

        // Out, and back again.
        let without = vec![
            written("", "wakes", "the sun"),
            written("", "runs", "go, go"),
        ];
        let matched = match_scenes(&matched.session, &pictured, without.clone()).unwrap();
        assert_eq!(matched.removed, [id("good-night")]);
        assert_eq!(matched.session.removed.len(), 1);
        let with = [without, vec![written("", "sleeps", "good night")]].concat();
        let matched = match_scenes(&matched.session, &pictured, with).unwrap();
        assert_eq!(ids(&matched), ["the-sun", "go-go", "good-night"]);
        assert!(matched.session.removed.is_empty());
    }

    #[test]
    fn an_edited_scene_is_known_by_what_did_not_change() {
        let (saved, pictured) = saved(ALL);
        let scenes = vec![
            written("", "wakes", "the moon"),
            written("", "eats", "yum"),
            written("", "jumps", "go, go"),
            written("", "sleeps", "good night"),
        ];
        let matched = match_scenes(&saved, &pictured, scenes).unwrap();
        assert_eq!(ids(&matched), ["the-sun", "yum", "go-go", "good-night"]);
    }

    #[test]
    fn it_stops_when_a_scene_could_be_new_or_an_old_one() {
        let (saved, pictured) = saved(ALL);
        let scenes = |id| {
            vec![
                written("", "wakes", "the sun"),
                written(id, "jumps", "hop"),
                written("", "sleeps", "good night"),
            ]
        };
        assert_eq!(
            match_scenes(&saved, &pictured, scenes("")),
            Err(DomainError::UnclearScenes {
                scenes: vec![2],
                saved: vec![id("go-go")],
            })
        );
        // Either answer settles it.
        let same = match_scenes(&saved, &pictured, scenes("go-go")).unwrap();
        assert!(same.added.is_empty() && same.removed.is_empty());
        let other = match_scenes(&saved, &pictured, scenes("hop")).unwrap();
        assert_eq!(other.added.len(), 1);
        assert_eq!(other.removed, [id("go-go")]);
        // Without a picture there is nothing to lose.
        let pictured = HashSet::from([id("the-sun")]);
        let matched = match_scenes(&saved, &pictured, scenes("")).unwrap();
        assert_eq!(ids(&matched), ["the-sun", "hop", "good-night"]);
        assert!(matched.session.removed.is_empty());
    }

    #[test]
    fn twins_keep_their_order_and_a_third_is_unclear() {
        let twin = || written("", "waits", "tick tock");
        let first = match_scenes(
            &Session::empty(1),
            &HashSet::new(),
            vec![twin(), written("", "wakes", "the sun"), twin()],
        )
        .unwrap();
        let pictured = HashSet::from([id("tick-tock"), id("tick-tock-2")]);
        let again = vec![written("", "wakes", "the sun"), twin(), twin()];
        let matched = match_scenes(&first.session, &pictured, again).unwrap();
        assert_eq!(ids(&matched), ["the-sun", "tick-tock", "tick-tock-2"]);
        assert!(match_scenes(&first.session, &pictured, vec![twin(), twin(), twin()]).is_err());
    }

    #[test]
    fn writing_ids_into_the_file_renames_scenes_and_keeps_their_pictures() {
        let (saved, pictured) = saved(ALL);
        let scenes = vec![
            written("dawn", "wakes", "the sun"),
            // The same cue, but a new id says that it is another scene.
            written("leap", "jumps", "go, go"),
            written("bed", "sleeps", "sweet dreams"),
        ];
        let matched = match_scenes(&saved, &pictured, scenes).unwrap();
        assert_eq!(
            matched.renamed,
            [(id("the-sun"), id("dawn")), (id("good-night"), id("bed"))]
        );
        assert_eq!(matched.added[0].id, id("leap"));
        assert_eq!(matched.removed, [id("go-go")]);

        let twice = vec![written("a", "x", "x"), written("a", "y", "y")];
        assert!(matches!(
            match_scenes(&saved, &pictured, twice),
            Err(DomainError::Duplicate(_))
        ));
    }

    #[test]
    fn pictures_of_a_forgotten_scene_are_found_by_its_id_and_never_taken_over() {
        let (saved, _) = saved(&[]);
        let pictured = HashSet::from([id("old-9"), id("yum")]);
        let mut scenes = vec![written("old-9", "flies", "up"), written("", "eats", "yum")];
        scenes.push(written("", "wakes", "the sun"));
        let matched = match_scenes(&saved, &pictured, scenes).unwrap();
        assert_eq!(ids(&matched), ["old-9", "yum-2", "the-sun"]);
        assert_eq!(matched.session.removed[0].id, id("yum"));
    }
}
