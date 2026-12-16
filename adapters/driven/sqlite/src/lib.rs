//! The library in one SQLite file. Holds picture names, never pictures.

use std::{
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use domain::{
    Attempt, Cost, NewAttempt, PictureName, Scene, Session, Sheet, Slug, Story, Subject,
    SubjectKind,
};
use ports::driven::{Library, PortError, PortResult};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};

/// Applied in order. Never edit one that has shipped: add the next.
const MIGRATIONS: &[&str] = &[include_str!("schema.sql")];

pub struct SqliteLibrary(Mutex<Connection>);

impl SqliteLibrary {
    pub fn open(path: &Path) -> PortResult<Self> {
        Self::start(Connection::open(path).map_err(failed)?)
    }

    fn start(mut db: Connection) -> PortResult<Self> {
        // The command line and the web app may have the file open together.
        db.busy_timeout(Duration::from_secs(5)).map_err(failed)?;
        db.pragma_update(None, "foreign_keys", true)
            .map_err(failed)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(failed)?;
        let done: usize = tx
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(failed)?;
        if done > MIGRATIONS.len() {
            return Err(PortError::new(
                "opening the library",
                "it was saved by a newer version of this app",
            ));
        }
        for sql in &MIGRATIONS[done..] {
            tx.execute_batch(sql).map_err(failed)?;
        }
        tx.pragma_update(None, "user_version", MIGRATIONS.len())
            .map_err(failed)?;
        tx.commit().map_err(failed)?;
        Ok(Self(Mutex::new(db)))
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        // A panic rolls its transaction back, so the connection is still good.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn failed(cause: rusqlite::Error) -> PortError {
    PortError::new("using the library", cause)
}

fn invalid(cause: impl std::error::Error + Send + Sync + 'static) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(cause))
}

fn slug(row: &Row<'_>, column: &str) -> rusqlite::Result<Slug> {
    Slug::parse(&row.get::<_, String>(column)?).map_err(invalid)
}

fn file(row: &Row<'_>) -> rusqlite::Result<PictureName> {
    PictureName::parse(&row.get::<_, String>("file")?).map_err(invalid)
}

fn kind_text(kind: SubjectKind) -> &'static str {
    match kind {
        SubjectKind::Character => "character",
        SubjectKind::Place => "place",
        SubjectKind::Thing => "thing",
    }
}

fn subject(row: &Row<'_>) -> rusqlite::Result<Subject> {
    Ok(Subject {
        slug: slug(row, "slug")?,
        name: row.get("name")?,
        // The table's CHECK allows only these three.
        kind: match row.get::<_, String>("kind")?.as_str() {
            "character" => SubjectKind::Character,
            "place" => SubjectKind::Place,
            _ => SubjectKind::Thing,
        },
        description: row.get("description")?,
    })
}

fn attempt(row: &Row<'_>) -> rusqlite::Result<Attempt> {
    Ok(Attempt {
        scene: row.get("scene")?,
        number: row.get("number")?,
        file: file(row)?,
        model: row.get("model")?,
        prompt: row.get("prompt")?,
        cost: Cost::micros(row.get("cost_micros")?),
        chosen: row.get("chosen")?,
    })
}

impl Library for SqliteLibrary {
    fn save_story(&self, story: &Story) -> PortResult<()> {
        let save = |db: &mut Connection| {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let name = story.slug.as_str();
            tx.execute(
                "INSERT INTO story (slug, title, style) VALUES (?1, ?2, ?3)
                 ON CONFLICT (slug) DO UPDATE SET title = excluded.title, style = excluded.style",
                params![name, story.title, story.style],
            )?;
            for s in &story.subjects {
                tx.execute(
                    "INSERT INTO subject (story, slug, position, name, kind, description)
                     VALUES (?1, ?2,
                        (SELECT COALESCE(MAX(position), 0) + 1 FROM subject WHERE story = ?1),
                        ?3, ?4, ?5)
                     ON CONFLICT (story, slug) DO UPDATE SET name = excluded.name,
                        kind = excluded.kind, description = excluded.description",
                    params![
                        name,
                        s.slug.as_str(),
                        s.name,
                        kind_text(s.kind),
                        s.description
                    ],
                )?;
            }
            tx.commit()
        };
        save(&mut self.db()).map_err(failed)
    }

    fn story(&self, story: &Slug) -> PortResult<Option<Story>> {
        let load = |db: &Connection| {
            let found = db
                .query_row(
                    "SELECT title, style FROM story WHERE slug = ?1",
                    [story.as_str()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((title, style)) = found else {
                return Ok(None);
            };
            let subjects = db
                .prepare("SELECT * FROM subject WHERE story = ?1 ORDER BY position")?
                .query_map([story.as_str()], subject)?
                .collect::<rusqlite::Result<_>>()?;
            Ok(Some(Story {
                slug: story.clone(),
                title,
                style,
                subjects,
            }))
        };
        load(&self.db()).map_err(failed)
    }

    fn save_session(&self, story: &Slug, session: &Session) -> PortResult<()> {
        let save = |db: &mut Connection| {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let key = params![story.as_str(), session.number];
            tx.execute(
                "INSERT INTO session (story, number) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                key,
            )?;
            tx.execute("DELETE FROM scene WHERE story = ?1 AND session = ?2", key)?;
            for (position, s) in (0_u32..).zip(&session.scenes) {
                tx.execute(
                    "INSERT INTO scene (story, session, number, position, moment, cue, page)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        story.as_str(),
                        session.number,
                        s.number,
                        position,
                        s.moment,
                        s.cue,
                        s.page
                    ],
                )?;
                for (place, subject) in (0_u32..).zip(&s.subjects) {
                    tx.execute(
                        "INSERT INTO scene_subject (story, session, scene, position, subject)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![
                            story.as_str(),
                            session.number,
                            s.number,
                            place,
                            subject.as_str()
                        ],
                    )?;
                }
            }
            tx.commit()
        };
        save(&mut self.db()).map_err(failed)
    }

    fn session(&self, story: &Slug, session: u32) -> PortResult<Option<Session>> {
        let load = |db: &Connection| {
            let key = params![story.as_str(), session];
            let exists = db
                .prepare("SELECT 1 FROM session WHERE story = ?1 AND number = ?2")?
                .exists(key)?;
            if !exists {
                return Ok(None);
            }
            let mut scenes = db
                .prepare("SELECT * FROM scene WHERE story = ?1 AND session = ?2 ORDER BY position")?
                .query_map(key, |r| {
                    Ok(Scene {
                        number: r.get("number")?,
                        moment: r.get("moment")?,
                        cue: r.get("cue")?,
                        page: r.get("page")?,
                        subjects: Vec::new(),
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut subjects = db.prepare(
                "SELECT subject FROM scene_subject
                 WHERE story = ?1 AND session = ?2 AND scene = ?3 ORDER BY position",
            )?;
            for scene in &mut scenes {
                scene.subjects = subjects
                    .query_map(params![story.as_str(), session, scene.number], |r| {
                        slug(r, "subject")
                    })?
                    .collect::<rusqlite::Result<_>>()?;
            }
            Ok(Some(Session {
                number: session,
                scenes,
            }))
        };
        load(&self.db()).map_err(failed)
    }

    fn save_sheet(&self, story: &Slug, sheet: &Sheet) -> PortResult<()> {
        self.db()
            .execute(
                "INSERT INTO sheet (story, subject, file, approved) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (story, subject) DO UPDATE SET file = excluded.file,
                    approved = excluded.approved",
                params![
                    story.as_str(),
                    sheet.subject.as_str(),
                    sheet.file.as_str(),
                    sheet.approved
                ],
            )
            .map_err(failed)?;
        Ok(())
    }

    fn sheets(&self, story: &Slug) -> PortResult<Vec<Sheet>> {
        let load = |db: &Connection| {
            db.prepare("SELECT * FROM sheet WHERE story = ?1 ORDER BY subject")?
                .query_map([story.as_str()], |r| {
                    Ok(Sheet {
                        subject: slug(r, "subject")?,
                        file: file(r)?,
                        approved: r.get("approved")?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
        };
        load(&self.db()).map_err(failed)
    }

    fn add_attempt(&self, story: &Slug, session: u32, new: NewAttempt) -> PortResult<Attempt> {
        let add = |db: &mut Connection| {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let key = params![story.as_str(), session, new.scene];
            tx.execute(
                "UPDATE attempt SET chosen = 0 WHERE story = ?1 AND session = ?2 AND scene = ?3",
                key,
            )?;
            let number: u32 = tx.query_row(
                "SELECT COALESCE(MAX(number), 0) + 1 FROM attempt
                 WHERE story = ?1 AND session = ?2 AND scene = ?3",
                key,
                |r| r.get(0),
            )?;
            let added = tx.query_row(
                "INSERT INTO attempt
                    (story, session, scene, number, file, model, prompt, cost_micros, chosen)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1) RETURNING *",
                params![
                    story.as_str(),
                    session,
                    new.scene,
                    number,
                    new.file.as_str(),
                    new.model,
                    new.prompt,
                    new.cost.as_micros()
                ],
                attempt,
            )?;
            tx.commit()?;
            Ok(added)
        };
        add(&mut self.db()).map_err(failed)
    }

    fn attempts(&self, story: &Slug, session: u32) -> PortResult<Vec<Attempt>> {
        let load = |db: &Connection| {
            db.prepare(
                "SELECT * FROM attempt WHERE story = ?1 AND session = ?2 ORDER BY scene, number",
            )?
            .query_map(params![story.as_str(), session], attempt)?
            .collect::<rusqlite::Result<Vec<_>>>()
        };
        load(&self.db()).map_err(failed)
    }

    fn choose(&self, story: &Slug, session: u32, scene: u32, attempt: u32) -> PortResult<bool> {
        let choose = |db: &mut Connection| {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "UPDATE attempt SET chosen = 0 WHERE story = ?1 AND session = ?2 AND scene = ?3",
                params![story.as_str(), session, scene],
            )?;
            let found = tx.execute(
                "UPDATE attempt SET chosen = 1
                 WHERE story = ?1 AND session = ?2 AND scene = ?3 AND number = ?4",
                params![story.as_str(), session, scene, attempt],
            )?;
            if found == 1 {
                tx.commit()?;
            }
            Ok(found == 1)
        };
        choose(&mut self.db()).map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meets_the_contract() {
        let db = Connection::open_in_memory().unwrap();
        ports::contract::library(&SqliteLibrary::start(db).unwrap());
    }

    #[test]
    fn everything_is_still_there_after_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        ports::contract::library(&SqliteLibrary::open(&path).unwrap());
        let tale = Slug::parse("fox-tale").unwrap();
        let reopened = SqliteLibrary::open(&path).unwrap();
        assert_eq!(reopened.story(&tale).unwrap().unwrap().title, "The Fox");
        assert_eq!(reopened.attempts(&tale, 1).unwrap().len(), 3);
    }

    #[test]
    fn a_library_from_a_newer_version_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "user_version", 99).unwrap();
        drop(db);
        assert!(SqliteLibrary::open(&path).is_err());
    }
}
