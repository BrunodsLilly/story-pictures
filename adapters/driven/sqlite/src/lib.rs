//! The library in one SQLite file. Holds picture names, never pictures.

use std::{
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use domain::{
    Attempt, Audience, Cost, NewAttempt, PictureName, RemovedScene, Scene, SceneId, Session, Sheet,
    Slug, Story, Subject, SubjectKind,
};
use ports::driven::{Library, PortError, PortResult};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};

/// Applied in order. Never edit one that has shipped: add the next.
const MIGRATIONS: &[&str] = &[
    include_str!("schema.sql"),
    include_str!("scene_ids.sql"),
    include_str!("audience.sql"),
];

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

fn scene_id(row: &Row<'_>, column: &str) -> rusqlite::Result<SceneId> {
    SceneId::parse(&row.get::<_, String>(column)?).map_err(invalid)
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
        scene: scene_id(row, "scene")?,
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

    fn save_session(
        &self,
        story: &Slug,
        session: &Session,
        renamed: &[(SceneId, SceneId)],
    ) -> PortResult<()> {
        let save = |db: &mut Connection| {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let key = params![story.as_str(), session.number];
            tx.execute(
                "INSERT INTO session (story, number, audience) VALUES (?1, ?2, ?3)
                 ON CONFLICT (story, number) DO UPDATE SET audience = excluded.audience",
                params![story.as_str(), session.number, session.audience.name()],
            )?;
            tx.execute("DELETE FROM scene WHERE story = ?1 AND session = ?2", key)?;
            tx.execute(
                "DELETE FROM removed_scene WHERE story = ?1 AND session = ?2",
                key,
            )?;
            for (from, to) in renamed {
                tx.execute(
                    "UPDATE attempt SET scene = ?4
                     WHERE story = ?1 AND session = ?2 AND scene = ?3",
                    params![story.as_str(), session.number, from.as_str(), to.as_str()],
                )?;
            }
            for s in &session.removed {
                tx.execute(
                    "INSERT INTO removed_scene (story, session, id, moment, cue)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        story.as_str(),
                        session.number,
                        s.id.as_str(),
                        s.moment,
                        s.cue
                    ],
                )?;
            }
            for s in &session.scenes {
                tx.execute(
                    "INSERT INTO scene (story, session, id, number, moment, cue, page, text)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        story.as_str(),
                        session.number,
                        s.id.as_str(),
                        s.number,
                        s.moment,
                        s.cue,
                        s.page,
                        s.text
                    ],
                )?;
                for (place, subject) in (0_u32..).zip(&s.subjects) {
                    tx.execute(
                        "INSERT INTO scene_subject (story, session, scene, position, subject)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![
                            story.as_str(),
                            session.number,
                            s.id.as_str(),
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
            let audience = db
                .query_row(
                    "SELECT audience FROM session WHERE story = ?1 AND number = ?2",
                    key,
                    |r| Audience::parse(&r.get::<_, String>(0)?).map_err(invalid),
                )
                .optional()?;
            let Some(audience) = audience else {
                return Ok(None);
            };
            let mut scenes = db
                .prepare("SELECT * FROM scene WHERE story = ?1 AND session = ?2 ORDER BY number")?
                .query_map(key, |r| {
                    Ok(Scene {
                        id: scene_id(r, "id")?,
                        number: r.get("number")?,
                        moment: r.get("moment")?,
                        cue: r.get("cue")?,
                        page: r.get("page")?,
                        subjects: Vec::new(),
                        text: r.get("text")?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut subjects = db.prepare(
                "SELECT subject FROM scene_subject
                 WHERE story = ?1 AND session = ?2 AND scene = ?3 ORDER BY position",
            )?;
            for scene in &mut scenes {
                scene.subjects = subjects
                    .query_map(params![story.as_str(), session, scene.id.as_str()], |r| {
                        slug(r, "subject")
                    })?
                    .collect::<rusqlite::Result<_>>()?;
            }
            let removed = db
                .prepare(
                    "SELECT * FROM removed_scene WHERE story = ?1 AND session = ?2 ORDER BY id",
                )?
                .query_map(key, |r| {
                    Ok(RemovedScene {
                        id: scene_id(r, "id")?,
                        moment: r.get("moment")?,
                        cue: r.get("cue")?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            Ok(Some(Session {
                number: session,
                audience,
                scenes,
                removed,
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

    fn approve_sheet(&self, story: &Slug, subject: &Slug, file: &PictureName) -> PortResult<bool> {
        let found = self
            .db()
            .execute(
                "UPDATE sheet SET approved = 1 WHERE story = ?1 AND subject = ?2 AND file = ?3",
                params![story.as_str(), subject.as_str(), file.as_str()],
            )
            .map_err(failed)?;
        Ok(found == 1)
    }

    fn add_attempt(&self, story: &Slug, session: u32, new: NewAttempt) -> PortResult<Attempt> {
        let add = |db: &mut Connection| {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let key = params![story.as_str(), session, new.scene.as_str()];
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
                    new.scene.as_str(),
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

    fn choose(
        &self,
        story: &Slug,
        session: u32,
        scene: &SceneId,
        attempt: u32,
    ) -> PortResult<bool> {
        let scene = scene.as_str();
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

    /// A library as the first version of the app left it: two sessions, pictures
    /// with several attempts, and pictures of a scene that had left the story.
    const FIRST_VERSION: &str = "
        INSERT INTO story VALUES ('tale', 'Tale', 'ink');
        INSERT INTO subject VALUES ('tale', 'fox', 1, 'Fox', 'character', 'red');
        INSERT INTO subject VALUES ('tale', 'owl', 2, 'Owl', 'character', 'grey');
        INSERT INTO session VALUES ('tale', 1), ('tale', 2);
        INSERT INTO scene VALUES
            ('tale', 1, 1, 0, 'wakes', 'sun', 7), ('tale', 1, 2, 1, 'runs', 'go', NULL),
            ('tale', 1, 10, 2, 'sleeps', 'night', 9), ('tale', 2, 1, 0, 'eats', 'yum', NULL);
        INSERT INTO scene_subject VALUES
            ('tale', 1, 1, 0, 'owl'), ('tale', 1, 1, 1, 'fox'), ('tale', 2, 1, 0, 'fox');
        INSERT INTO attempt VALUES
            ('tale', 1, 1, 1, 'tale/s01/scene-01.png', 'by hand', 'p', 0, 1, '2026-12-15 08:00:00'),
            ('tale', 1, 2, 1, 'tale/s01/scene-02.png', 'm', 'p', 50400, 1, '2026-12-15 08:01:00'),
            ('tale', 1, 2, 2, 'tale/s01/scene-02-2.png', 'm', 'q', 50400, 0, '2026-12-15 08:02:00'),
            ('tale', 1, 12, 1, 'tale/s01/scene-12.png', 'm',
                'Draw one picture: flies' || char(10) || 'Style: ink', 1, 1, '2026-12-15 08:03:00'),
            ('tale', 2, 1, 1, 'tale/s02/scene-01.png', 'm', 'p', 1, 1, '2026-12-15 08:04:00');
    ";

    #[test]
    fn an_old_library_keeps_every_picture_on_its_own_scene() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "foreign_keys", true).unwrap();
        db.execute_batch(MIGRATIONS[0]).unwrap();
        db.execute_batch(FIRST_VERSION).unwrap();
        db.pragma_update(None, "user_version", 1).unwrap();
        drop(db);

        let library = SqliteLibrary::open(&path).unwrap();
        let tale = Slug::parse("tale").unwrap();
        let session = library.session(&tale, 1).unwrap().unwrap();
        let scenes: Vec<_> = session
            .scenes
            .iter()
            .map(|s| (s.number, s.id.as_str(), s.moment.as_str(), s.page))
            .collect();
        assert_eq!(
            scenes,
            [
                (1, "old-1", "wakes", Some(7)),
                (2, "old-2", "runs", None),
                (3, "old-10", "sleeps", Some(9)),
            ]
        );
        assert!(session.scenes.iter().all(|s| s.text.is_none()));
        assert_eq!(session.audience, Audience::Child);
        let with: Vec<_> = session.scenes[0]
            .subjects
            .iter()
            .map(Slug::as_str)
            .collect();
        assert_eq!(with, ["owl", "fox"]);
        assert_eq!(session.removed.len(), 1);
        assert_eq!(session.removed[0].id.as_str(), "old-12");
        assert_eq!(session.removed[0].moment, "flies");

        let pictures = |session| -> Vec<(String, u32, String, bool)> {
            let all = library.attempts(&tale, session).unwrap();
            all.iter()
                .map(|a| (a.scene.to_string(), a.number, a.file.to_string(), a.chosen))
                .collect()
        };
        let is = |scene: &str, number, file: &str, chosen| {
            (scene.to_owned(), number, file.to_owned(), chosen)
        };
        assert_eq!(
            pictures(1),
            [
                is("old-1", 1, "tale/s01/scene-01.png", true),
                is("old-12", 1, "tale/s01/scene-12.png", true),
                is("old-2", 1, "tale/s01/scene-02.png", true),
                is("old-2", 2, "tale/s01/scene-02-2.png", false),
            ]
        );
        assert_eq!(pictures(2), [is("old-1", 1, "tale/s02/scene-01.png", true)]);
        let drawn: String = library
            .db()
            .query_row(
                "SELECT drawn_at FROM attempt WHERE file = 'tale/s01/scene-02-2.png'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(drawn, "2026-12-15 08:02:00");
        let broken: usize = library
            .db()
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(broken, 0);
        drop(library);
        // Opening again changes nothing more.
        let library = SqliteLibrary::open(&path).unwrap();
        assert_eq!(library.session(&tale, 1).unwrap(), Some(session));
    }

    /// The second version, which is the last one without an audience.
    #[test]
    fn a_library_from_before_audiences_opens_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let tale = Slug::parse("tale").unwrap();
        let everything = |db: &Connection| -> Vec<String> {
            let rows = |table: &str, columns: &str| -> Vec<String> {
                let sql = format!("SELECT json_array({columns}) FROM {table} ORDER BY 1");
                let mut all = db.prepare(&sql).unwrap();
                let rows = all.query_map([], |r| r.get(0)).unwrap();
                rows.map(Result::unwrap).collect()
            };
            [
                rows("story", "slug, title, style"),
                rows("subject", "story, slug, position, name, kind, description"),
                rows("sheet", "story, subject, file, approved"),
                rows("session", "story, number"),
                rows(
                    "scene",
                    "story, session, id, number, moment, cue, page, text",
                ),
                rows("scene_subject", "story, session, scene, position, subject"),
                rows(
                    "attempt",
                    "story, session, scene, number, file, chosen, drawn_at",
                ),
            ]
            .concat()
        };
        let db = Connection::open(&path).unwrap();
        db.execute_batch(MIGRATIONS[0]).unwrap();
        db.execute_batch(FIRST_VERSION).unwrap();
        db.execute_batch("INSERT INTO sheet VALUES ('tale', 'fox', 'tale/fox.png', 1);")
            .unwrap();
        db.execute_batch(MIGRATIONS[1]).unwrap();
        db.pragma_update(None, "user_version", 2).unwrap();
        let before = everything(&db);
        drop(db);

        let library = SqliteLibrary::open(&path).unwrap();
        assert_eq!(everything(&library.db()), before);
        for number in [1, 2] {
            let session = library.session(&tale, number).unwrap().unwrap();
            assert_eq!(session.audience, Audience::Child);
        }
        // One that a later version may know is never taken for another.
        library
            .db()
            .execute("UPDATE session SET audience = 'grandparent'", [])
            .unwrap();
        assert!(library.session(&tale, 1).is_err());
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
