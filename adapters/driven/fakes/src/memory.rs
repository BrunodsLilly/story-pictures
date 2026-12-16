use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};

use domain::{ApiKey, Attempt, Image, NewAttempt, PictureName, Session, Sheet, Slug, Story};
use ports::driven::{KeyStore, Library, PictureStore, PortError, PortResult};

#[derive(Default)]
struct Shelf {
    stories: HashMap<Slug, Story>,
    sessions: HashMap<(Slug, u32), Session>,
    sheets: HashMap<Slug, Vec<Sheet>>,
    attempts: HashMap<(Slug, u32), Vec<Attempt>>,
}

#[derive(Default)]
pub struct MemoryLibrary(Mutex<Shelf>);

impl MemoryLibrary {
    fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.0.lock().expect("a test panicked while saving")
    }
}

impl Library for MemoryLibrary {
    fn save_story(&self, story: &Story) -> PortResult<()> {
        let mut shelf = self.shelf();
        let merged = match shelf.stories.remove(&story.slug) {
            Some(saved) => saved.merge(story.clone()),
            None => story.clone(),
        };
        shelf.stories.insert(story.slug.clone(), merged);
        Ok(())
    }

    fn story(&self, story: &Slug) -> PortResult<Option<Story>> {
        Ok(self.shelf().stories.get(story).cloned())
    }

    fn save_session(&self, story: &Slug, session: &Session) -> PortResult<()> {
        let key = (story.clone(), session.number);
        self.shelf().sessions.insert(key, session.clone());
        Ok(())
    }

    fn session(&self, story: &Slug, session: u32) -> PortResult<Option<Session>> {
        Ok(self
            .shelf()
            .sessions
            .get(&(story.clone(), session))
            .cloned())
    }

    fn save_sheet(&self, story: &Slug, sheet: &Sheet) -> PortResult<()> {
        let mut shelf = self.shelf();
        let sheets = shelf.sheets.entry(story.clone()).or_default();
        sheets.retain(|s| s.subject != sheet.subject);
        sheets.push(sheet.clone());
        Ok(())
    }

    fn sheets(&self, story: &Slug) -> PortResult<Vec<Sheet>> {
        Ok(self.shelf().sheets.get(story).cloned().unwrap_or_default())
    }

    fn add_attempt(&self, story: &Slug, session: u32, new: NewAttempt) -> PortResult<Attempt> {
        let mut shelf = self.shelf();
        let attempts = shelf.attempts.entry((story.clone(), session)).or_default();
        let mut number = 1;
        for old in attempts.iter_mut().filter(|a| a.scene == new.scene) {
            old.chosen = false;
            number = number.max(old.number + 1);
        }
        let attempt = Attempt {
            scene: new.scene,
            number,
            file: new.file,
            model: new.model,
            prompt: new.prompt,
            cost: new.cost,
            chosen: true,
        };
        attempts.push(attempt.clone());
        attempts.sort_by_key(|a| (a.scene, a.number));
        Ok(attempt)
    }

    fn attempts(&self, story: &Slug, session: u32) -> PortResult<Vec<Attempt>> {
        let key = (story.clone(), session);
        Ok(self.shelf().attempts.get(&key).cloned().unwrap_or_default())
    }

    fn choose(&self, story: &Slug, session: u32, scene: u32, attempt: u32) -> PortResult<bool> {
        let mut shelf = self.shelf();
        let attempts = shelf.attempts.entry((story.clone(), session)).or_default();
        let found = attempts
            .iter()
            .any(|a| a.scene == scene && a.number == attempt);
        if found {
            for a in attempts.iter_mut().filter(|a| a.scene == scene) {
                a.chosen = a.number == attempt;
            }
        }
        Ok(found)
    }
}

#[derive(Default)]
pub struct MemoryKeys(Mutex<Option<ApiKey>>);

impl KeyStore for MemoryKeys {
    fn save(&self, key: &ApiKey) -> PortResult<()> {
        *self.0.lock().expect("a test panicked while saving") = Some(key.clone());
        Ok(())
    }

    fn load(&self) -> PortResult<Option<ApiKey>> {
        let key = self.0.lock().expect("a test panicked while saving");
        Ok(key.clone())
    }
}

#[derive(Default)]
pub struct MemoryPictures(Mutex<HashMap<String, Image>>);

impl PictureStore for MemoryPictures {
    fn save(&self, hint: &str, image: &Image) -> PortResult<PictureName> {
        let mut pictures = self.0.lock().expect("a test panicked while saving");
        let extension = image.format.extension();
        let mut name = format!("{hint}.{extension}");
        let mut copy = 2;
        while pictures.contains_key(&name) {
            name = format!("{hint}-{copy}.{extension}");
            copy += 1;
        }
        let parsed = PictureName::parse(&name).map_err(|e| PortError::new("saving", e))?;
        pictures.insert(name, image.clone());
        Ok(parsed)
    }

    fn load(&self, name: &PictureName) -> PortResult<Image> {
        let pictures = self.0.lock().expect("a test panicked while saving");
        pictures
            .get(name.as_str())
            .cloned()
            .ok_or_else(|| PortError::new("loading a picture", format!("no {name}")))
    }
}
