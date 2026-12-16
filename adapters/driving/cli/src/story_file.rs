//! Reads a story and one session written by hand in TOML.

use std::{error::Error, fs, path::Path};

use domain::{Image, SceneId, Slug, Story, Subject, SubjectKind, WrittenScene};
use ports::driving::Draft;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoryFile {
    story: String,
    title: String,
    style: String,
    session: u32,
    #[serde(default)]
    subjects: Vec<SubjectEntry>,
    scenes: Vec<SceneEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubjectEntry {
    id: String,
    name: String,
    kind: Kind,
    description: String,
    /// Relative to the story file.
    sheet: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Character,
    Place,
    Thing,
}

/// Scenes are numbered in the order they are written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneEntry {
    id: Option<String>,
    moment: String,
    cue: String,
    page: Option<u32>,
    #[serde(default)]
    with: Vec<String>,
    /// The words read while the picture is shown.
    text: Option<String>,
}

pub fn read(path: &Path) -> Result<Draft, Box<dyn Error>> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: StoryFile = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let folder = path.parent().unwrap_or(Path::new(""));

    let mut subjects = Vec::new();
    let mut sheets = Vec::new();
    for entry in file.subjects {
        let slug = Slug::parse(&entry.id)?;
        if let Some(sheet) = entry.sheet {
            let sheet = folder.join(sheet);
            let bytes = fs::read(&sheet).map_err(|e| format!("{}: {e}", sheet.display()))?;
            let image = Image::from_bytes(bytes)
                .ok_or_else(|| format!("{}: not a PNG, JPEG, WebP or SVG", sheet.display()))?;
            sheets.push((slug.clone(), image));
        }
        subjects.push(Subject {
            slug,
            name: entry.name,
            kind: match entry.kind {
                Kind::Character => SubjectKind::Character,
                Kind::Place => SubjectKind::Place,
                Kind::Thing => SubjectKind::Thing,
            },
            description: entry.description,
        });
    }
    let mut scenes = Vec::new();
    for entry in file.scenes {
        scenes.push(WrittenScene {
            id: entry.id.as_deref().map(SceneId::parse).transpose()?,
            moment: entry.moment,
            cue: entry.cue,
            page: entry.page,
            subjects: entry
                .with
                .iter()
                .map(|s| Slug::parse(s))
                .collect::<Result<_, _>>()?,
            text: entry.text,
        });
    }
    Ok(Draft {
        story: Story {
            slug: Slug::parse(&file.story)?,
            title: file.title,
            style: file.style,
            subjects,
        },
        session: file.session,
        scenes,
        sheets,
    })
}
