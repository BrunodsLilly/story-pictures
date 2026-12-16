# Story pictures

Turns a story into a printable picture booklet, so a child can follow along while you read aloud from a book without pictures.

It works from a story file written by hand. The pictures can come from three places:

- **By hand:** the app gives you a prompt and the sheets to attach, you make the picture in another app such as Gemini, and hand the file back. Free here, and needs no key.
- **`--painter gemini`:** Google's Nano Banana 3 draws them, at about 5 cents each.
- **`--painter pretend`:** labelled placeholder cards, free, for trying things out.

Below, `story` is short for running it from this folder:

```bash
alias story='cargo run -q -p cli --'
```

## Try it

```bash
story --painter pretend import examples/lantern-fox.toml
story --painter pretend approve lantern-fox fen odile
story --painter pretend draw lantern-fox 1
story --painter pretend book lantern-fox 1
```

Open `lantern-fox-1.html` in a browser and print it, landscape, on US Letter.

Pretend pictures have their own library, so give `--painter pretend` to every command for them. Without it, every command uses the real library.

## Pictures made by hand

1. Load the story, look at the sheets, and approve them:

   ```bash
   story import examples/lantern-fox.toml
   story approve lantern-fox fen odile
   ```

2. See what to do for each scene that has no picture yet, or for one scene with `--scene 3`:

   ```bash
   story prompts lantern-fox 1
   ```

   Attach the sheets in the order shown, because the prompt calls them picture 1, picture 2 and so on. In a Mac file dialog, Cmd+Shift+G takes a pasted path. Ask for a wide picture, 16:9, if the app has that setting. Start a new chat for each scene, so that it is drawn from the sheets and not from an earlier scene.

3. Save the picture and hand it over. It must be a PNG, JPEG or WebP. It is copied, so your file stays as it is:

   ```bash
   story use lantern-fox 1 3 ~/Downloads/picture.png
   ```

   Doing this again for the same scene adds an attempt; `story choose` goes back. If you edit the story file, import it and run `story prompts` again before making more pictures: `use` records the words as they are now.

4. When every scene has a picture, make the booklet:

   ```bash
   story book lantern-fox 1
   ```

Pictures go into the booklet at full size. Seven of 7 to 8 MB each make a file of about 74 MB, which Chrome opens and prints.

## Pictures drawn by Gemini

1. Create a key in [Google AI Studio](https://aistudio.google.com/apikey) and turn on billing; there is no free tier for this model.
2. Store it. The command asks for the key and does not show it:

   ```bash
   story key set
   ```

3. Import and approve as above, then name the painter when you draw:

   ```bash
   story draw lantern-fox 1 --scene 1 --painter gemini
   ```

`draw` shows the cost and asks before it spends. The estimate covers the picture and its sheets; the prompt and the model's thinking add a little, and the cost shown after each picture is worked out from what Google says it used. Nothing is retried by itself. If a message says a picture may have been charged, look at your usage in AI Studio before drawing it again.

The key is in your login Keychain, as `story-pictures`. macOS may ask for permission after the program is rebuilt. Delete the item in the Keychain Access app to remove the key. Requests ask Google not to store them.

## Commands

| Command | What it does |
|---|---|
| `story key set` | Stores the Gemini API key in the Keychain. |
| `story import <file>` | Loads a story and one session. Run it again after editing the file. |
| `story approve <story> <subject>...` | Approves reference sheets. Nothing is drawn from an unapproved one. |
| `story prompts <story> <session>` | Shows the prompt and sheets for each scene with no picture yet. `--scene 2` shows one. |
| `story use <story> <session> <scene> <file>` | Uses a picture made in another app. |
| `story draw <story> <session> --painter <painter>` | Draws the scenes with no picture yet. `--scene 2` draws one again. |
| `story choose <story> <session> <scene> <attempt>` | Goes back to an earlier attempt. |
| `story book <story> <session>` | Makes the booklet. |

Stories live in `~/Library/Application Support/story-pictures`. Change that with `--home` or `STORY_HOME`. Pretend pictures have their own library inside it, `pretend/`, which only `--painter pretend` opens.

## Writing a story file

See [examples/lantern-fox.toml](examples/lantern-fox.toml). Descriptions go into every prompt word for word. The app already asks for natural poses and clear feelings, and says that the sheets only show what everyone looks like, so `style` needs only the look of the pictures. Say what each character does and feels in the scene's `moment`; those words come first. A character needs a sheet; a place or thing can go by its description. A scene can have up to 4 characters, and up to 10 sheets for places and things. For real pictures, sheets must be PNG, JPEG or WebP. A later session only has to describe who is new. Changing a scene, a description or `style` marks the pictures made from the old words as outdated, and `style` counts for every scene in the story; a new version of the app does not. Put your own files in `books/`, which git ignores.

## Checks

```bash
cargo xtask check
```
