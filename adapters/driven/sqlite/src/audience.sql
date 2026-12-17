-- Whom a session is for. Until now every book was for a child who follows a
-- story. No list of names here: an unknown one is refused when it is read.

ALTER TABLE session ADD COLUMN audience TEXT NOT NULL DEFAULT 'child';
