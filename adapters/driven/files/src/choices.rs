use std::{
    fs::{self, File},
    io::{self, ErrorKind, Write},
    path::PathBuf,
};

use ports::driven::{ChoiceStore, PortError, PortResult, SavedChoices};
use serde::{Deserialize, Serialize};

const ABOUT: &str = "# Who works when nobody is named. Written by the app. Never put a key here.\n";

/// A small TOML file that a person can also read and correct.
pub struct ChoiceFile {
    path: PathBuf,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entries {
    painter: Option<String>,
    thinker: Option<String>,
}

impl ChoiceFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Written beside it first, so that a crash never leaves half a file.
    fn replace(&self, text: &str) -> io::Result<()> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = self.path.with_extension("new");
        let mut file = File::create(&new)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&new, &self.path)
    }
}

impl ChoiceStore for ChoiceFile {
    fn save(&self, choices: &SavedChoices) -> PortResult<()> {
        let saving = |e: &dyn std::fmt::Display| PortError::new("saving your choice", e);
        let entries = Entries {
            painter: choices.painter.clone(),
            thinker: choices.thinker.clone(),
        };
        let text = toml::to_string(&entries).map_err(|e| saving(&e))?;
        self.replace(&format!("{ABOUT}{text}"))
            .map_err(|e| saving(&e))
    }

    fn load(&self) -> PortResult<SavedChoices> {
        let reading = |why: &str| {
            let why = format!("{why}. Correct or delete {}", self.path.display());
            PortError::new("reading your saved choice", why)
        };
        let text = match fs::read_to_string(&self.path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(SavedChoices::default()),
            other => other.map_err(|e| reading(&e.to_string()))?,
        };
        // Its full error shows the line, which could hold something private.
        let entries: Entries = toml::from_str(&text)
            .map_err(|_| reading("it may only name a painter and a thinker"))?;
        Ok(SavedChoices {
            painter: entries.painter,
            thinker: entries.thinker,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meets_the_contract() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new/settings.toml");
        ports::contract::choice_store(&ChoiceFile::new(path));
        // Nothing is left beside it.
        assert_eq!(fs::read_dir(dir.path().join("new")).unwrap().count(), 1);
    }

    #[test]
    fn a_file_that_cannot_be_understood_is_never_taken_for_no_choice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let file = ChoiceFile::new(path.clone());
        for text in ["painter = ", "painter = 3", "key = \"secret\"", "\u{0}"] {
            fs::write(&path, text).unwrap();
            let error = file.load().unwrap_err().to_string();
            assert!(error.contains(path.to_str().unwrap()), "{error}");
            assert!(!error.contains("secret"), "{error}");
        }
    }
}
