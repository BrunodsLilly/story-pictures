CREATE TABLE story (
    slug  TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    style TEXT NOT NULL
) STRICT;

CREATE TABLE subject (
    story       TEXT NOT NULL REFERENCES story (slug),
    slug        TEXT NOT NULL,
    position    INTEGER NOT NULL,
    name        TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('character', 'place', 'thing')),
    description TEXT NOT NULL,
    PRIMARY KEY (story, slug)
) STRICT;

CREATE TABLE sheet (
    story    TEXT NOT NULL,
    subject  TEXT NOT NULL,
    file     TEXT NOT NULL,
    approved INTEGER NOT NULL CHECK (approved IN (0, 1)),
    PRIMARY KEY (story, subject),
    FOREIGN KEY (story, subject) REFERENCES subject (story, slug)
) STRICT;

CREATE TABLE session (
    story  TEXT NOT NULL REFERENCES story (slug),
    number INTEGER NOT NULL,
    PRIMARY KEY (story, number)
) STRICT;

CREATE TABLE scene (
    story   TEXT NOT NULL,
    session INTEGER NOT NULL,
    number  INTEGER NOT NULL,
    position INTEGER NOT NULL,
    moment  TEXT NOT NULL,
    cue     TEXT NOT NULL,
    page    INTEGER,
    PRIMARY KEY (story, session, number),
    FOREIGN KEY (story, session) REFERENCES session (story, number)
) STRICT;

CREATE TABLE scene_subject (
    story    TEXT NOT NULL,
    session  INTEGER NOT NULL,
    scene    INTEGER NOT NULL,
    position INTEGER NOT NULL,
    subject  TEXT NOT NULL,
    PRIMARY KEY (story, session, scene, position),
    FOREIGN KEY (story, session, scene) REFERENCES scene (story, session, number) ON DELETE CASCADE,
    FOREIGN KEY (story, subject) REFERENCES subject (story, slug)
) STRICT;

-- Not tied to scene: pictures outlive an edited scene list.
CREATE TABLE attempt (
    story       TEXT NOT NULL,
    session     INTEGER NOT NULL,
    scene       INTEGER NOT NULL,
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
