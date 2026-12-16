-- Scenes get an id, and pictures belong to it. Until now both went by the
-- scene's number, so a scene that moved left its pictures behind. Scene 4 of an
-- earlier library becomes `old-4`. Scenes also get the words read aloud.

ALTER TABLE scene RENAME TO numbered_scene;
ALTER TABLE scene_subject RENAME TO numbered_scene_subject;
ALTER TABLE attempt RENAME TO numbered_attempt;
DROP INDEX one_chosen_attempt;

CREATE TABLE scene (
    story   TEXT NOT NULL,
    session INTEGER NOT NULL,
    id      TEXT NOT NULL,
    number  INTEGER NOT NULL,
    moment  TEXT NOT NULL,
    cue     TEXT NOT NULL,
    page    INTEGER,
    text    TEXT,
    PRIMARY KEY (story, session, id),
    UNIQUE (story, session, number),
    FOREIGN KEY (story, session) REFERENCES session (story, number)
) STRICT;

CREATE TABLE scene_subject (
    story    TEXT NOT NULL,
    session  INTEGER NOT NULL,
    scene    TEXT NOT NULL,
    position INTEGER NOT NULL,
    subject  TEXT NOT NULL,
    PRIMARY KEY (story, session, scene, position),
    FOREIGN KEY (story, session, scene) REFERENCES scene (story, session, id) ON DELETE CASCADE,
    FOREIGN KEY (story, subject) REFERENCES subject (story, slug)
) STRICT;

-- Scenes no longer in the session that have pictures, so that they can come back.
CREATE TABLE removed_scene (
    story   TEXT NOT NULL,
    session INTEGER NOT NULL,
    id      TEXT NOT NULL,
    moment  TEXT NOT NULL,
    cue     TEXT NOT NULL,
    PRIMARY KEY (story, session, id),
    FOREIGN KEY (story, session) REFERENCES session (story, number)
) STRICT;

-- Not tied to scene: pictures outlive an edited scene list.
CREATE TABLE attempt (
    story       TEXT NOT NULL,
    session     INTEGER NOT NULL,
    scene       TEXT NOT NULL,
    number      INTEGER NOT NULL,
    file        TEXT NOT NULL,
    model       TEXT NOT NULL,
    prompt      TEXT NOT NULL,
    cost_micros INTEGER NOT NULL,
    chosen      INTEGER NOT NULL CHECK (chosen IN (0, 1)),
    drawn_at    TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (story, session, scene, number),
    FOREIGN KEY (story, session) REFERENCES session (story, number)
) STRICT;

CREATE UNIQUE INDEX one_chosen_attempt ON attempt (story, session, scene) WHERE chosen = 1;

INSERT INTO scene (story, session, id, number, moment, cue, page)
SELECT story, session, 'old-' || number, position + 1, moment, cue, page FROM numbered_scene;

INSERT INTO scene_subject (story, session, scene, position, subject)
SELECT story, session, 'old-' || scene, position, subject FROM numbered_scene_subject;

INSERT INTO attempt
    (story, session, scene, number, file, model, prompt, cost_micros, chosen, drawn_at)
SELECT story, session, 'old-' || scene, number, file, model, prompt, cost_micros, chosen, drawn_at
FROM numbered_attempt;

-- Pictures whose scene had already left the story. The prompt starts with what
-- the picture shows, which is enough to know the scene again if it comes back.
INSERT INTO removed_scene (story, session, id, moment, cue)
SELECT story, session, 'old-' || scene,
    substr(prompt, 19, instr(prompt || char(10), char(10)) - 19), ''
FROM numbered_attempt AS a
WHERE chosen = 1 AND prompt LIKE 'Draw one picture: %' AND NOT EXISTS (
    SELECT 1 FROM numbered_scene AS s
    WHERE s.story = a.story AND s.session = a.session AND s.number = a.scene
);

DROP TABLE numbered_scene_subject;
DROP TABLE numbered_scene;
DROP TABLE numbered_attempt;
