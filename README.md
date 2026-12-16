# Story pictures

Turns a story into a printable picture booklet, so a child can follow along while you read aloud from a book without pictures.

Today it works from a story file written by hand and draws **pretend pictures** (labelled placeholder cards). They are free and need no key. The Gemini painter comes next.

## Try it

```bash
cargo run -q -p cli -- import examples/lantern-fox.toml
cargo run -q -p cli -- approve lantern-fox fen odile
cargo run -q -p cli -- draw lantern-fox 1
cargo run -q -p cli -- book lantern-fox 1
```

Open `lantern-fox-1.html` in a browser and print it, landscape, on US Letter.

| Command | What it does |
|---|---|
| `story import <file>` | Loads a story and one session. Run it again after editing the file. |
| `story approve <story> <subject>...` | Approves reference sheets. Nothing is drawn from an unapproved one. |
| `story draw <story> <session>` | Draws the scenes with no picture yet. `--scene 2` draws one again. |
| `story choose <story> <session> <scene> <attempt>` | Goes back to an earlier attempt. |
| `story book <story> <session>` | Makes the booklet. |

Stories live in `~/Library/Application Support/story-pictures`. Change that with `--home` or `STORY_HOME`. Pretend pictures have their own library inside it, `pretend/`.

## Writing a story file

See [examples/lantern-fox.toml](examples/lantern-fox.toml). Descriptions go into every prompt word for word. A character needs a sheet; a place or thing can go by its description. A later session only has to describe who is new. Put your own files in `books/`, which git ignores.

## Checks

```bash
cargo xtask check
```
