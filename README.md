# Story pictures

Turns a story into a printable picture booklet, so a child can follow along while you read aloud from a book without pictures.

It works from a story file written by hand. By default it draws **pretend pictures** (labelled placeholder cards), which are free and need no key. With `--painter gemini` it draws **real pictures** with Google's Nano Banana 3, at about 5 cents each.

## Try it

```bash
cargo run -q -p cli -- import examples/lantern-fox.toml
cargo run -q -p cli -- approve lantern-fox fen odile
cargo run -q -p cli -- draw lantern-fox 1
cargo run -q -p cli -- book lantern-fox 1
```

Open `lantern-fox-1.html` in a browser and print it, landscape, on US Letter.

## Real pictures

1. Create a key in [Google AI Studio](https://aistudio.google.com/apikey) and turn on billing; there is no free tier for this model.
2. Store it. The command asks for the key and does not show it:

   ```bash
   cargo run -q -p cli -- key set
   ```

3. Give `--painter gemini` to **every** command for the story, because real pictures have their own library:

   ```bash
   cargo run -q -p cli -- --painter gemini import examples/lantern-fox.toml
   cargo run -q -p cli -- --painter gemini approve lantern-fox fen odile
   cargo run -q -p cli -- --painter gemini draw lantern-fox 1 --scene 1
   ```

`draw` shows the cost and asks before it spends. The estimate covers the picture and its sheets; the prompt and the model's thinking add a little, and the cost shown after each picture is worked out from what Google says it used. Nothing is retried by itself. If a message says a picture may have been charged, look at your usage in AI Studio before drawing it again.

The key is in your login Keychain, as `story-pictures`. macOS may ask for permission after the program is rebuilt. Delete the item in the Keychain Access app to remove the key. Requests ask Google not to store them.

## Commands

| Command | What it does |
|---|---|
| `story key set` | Stores the Gemini API key in the Keychain. |
| `story import <file>` | Loads a story and one session. Run it again after editing the file. |
| `story approve <story> <subject>...` | Approves reference sheets. Nothing is drawn from an unapproved one. |
| `story draw <story> <session>` | Draws the scenes with no picture yet. `--scene 2` draws one again. |
| `story choose <story> <session> <scene> <attempt>` | Goes back to an earlier attempt. |
| `story book <story> <session>` | Makes the booklet. |

Stories live in `~/Library/Application Support/story-pictures`. Change that with `--home` or `STORY_HOME`. Pretend pictures have their own library inside it, `pretend/`. `--painter` is `pretend` (the default) or `gemini`.

## Writing a story file

See [examples/lantern-fox.toml](examples/lantern-fox.toml). Descriptions go into every prompt word for word. A character needs a sheet; a place or thing can go by its description. A scene can have up to 4 characters, and up to 10 sheets for places and things. For real pictures, sheets must be PNG, JPEG or WebP. A later session only has to describe who is new. Put your own files in `books/`, which git ignores.

## Checks

```bash
cargo xtask check
```
