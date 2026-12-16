use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};

use domain::{
    ApiKey, Attempt, Image, NewAttempt, PictureName, Provider, SceneId, Session, Sheet, Slug, Story,
};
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

    fn save_session(
        &self,
        story: &Slug,
        session: &Session,
        renamed: &[(SceneId, SceneId)],
    ) -> PortResult<()> {
        let mut shelf = self.shelf();
        let key = (story.clone(), session.number);
        let attempts = shelf.attempts.entry(key.clone()).or_default();
        for attempt in attempts.iter_mut() {
            if let Some((_, to)) = renamed.iter().find(|(from, _)| *from == attempt.scene) {
                attempt.scene = to.clone();
            }
        }
        sort(attempts);
        shelf.sessions.insert(key, session.clone());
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

    fn approve_sheet(&self, story: &Slug, subject: &Slug, file: &PictureName) -> PortResult<bool> {
        let mut shelf = self.shelf();
        let sheets = shelf.sheets.entry(story.clone()).or_default();
        let found = sheets
            .iter_mut()
            .find(|s| s.subject == *subject && s.file == *file);
        Ok(found.map(|s| s.approved = true).is_some())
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
        sort(attempts);
        Ok(attempt)
    }

    fn attempts(&self, story: &Slug, session: u32) -> PortResult<Vec<Attempt>> {
        let key = (story.clone(), session);
        Ok(self.shelf().attempts.get(&key).cloned().unwrap_or_default())
    }

    fn choose(
        &self,
        story: &Slug,
        session: u32,
        scene: &SceneId,
        attempt: u32,
    ) -> PortResult<bool> {
        let mut shelf = self.shelf();
        let attempts = shelf.attempts.entry((story.clone(), session)).or_default();
        let found = attempts
            .iter()
            .any(|a| a.scene == *scene && a.number == attempt);
        if found {
            for a in attempts.iter_mut().filter(|a| a.scene == *scene) {
                a.chosen = a.number == attempt;
            }
        }
        Ok(found)
    }
}

fn sort(attempts: &mut [Attempt]) {
    attempts.sort_by(|a, b| (&a.scene, a.number).cmp(&(&b.scene, b.number)));
}

#[derive(Default)]
pub struct MemoryKeys(Mutex<HashMap<Provider, ApiKey>>);

impl KeyStore for MemoryKeys {
    fn save(&self, provider: &Provider, key: &ApiKey) -> PortResult<()> {
        let mut keys = self.0.lock().expect("a test panicked while saving");
        keys.insert(provider.clone(), key.clone());
        Ok(())
    }

    fn load(&self, provider: &Provider) -> PortResult<Option<ApiKey>> {
        let keys = self.0.lock().expect("a test panicked while saving");
        Ok(keys.get(provider).cloned())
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
