# Story pictures

Turns a story into a picture booklet, to print or to read on a phone or computer, so a child can follow along while you read aloud from a book without pictures.

Give it a plain text and it plans the pictures, with a language model that you choose. Or plan them yourself in a story file. The pictures can come from three places:

- **By hand:** the app gives you a prompt and the sheets to attach, you make the picture in another app such as Gemini, and hand the file back. Free here, and needs no key.
- **`--painter gemini`:** Google's Nano Banana 3 draws them, at about 5 cents each.
- **`--painter pretend`:** labelled placeholder cards, free, for trying things out.

Below, `story` is short for running it from this folder:

```bash
alias story='cargo run -q -p cli --'
```

## From a plain text to a booklet

Save the text as plain text (UTF-8), up to 6,000 words for one sitting. Try it for free first. The pretend model only counts words, and the cards show what would be drawn:

```bash
story make chapter-1.txt --thinker pretend --painter pretend
```

For a real one, set up Gemini as described [below](#pictures-drawn-by-gemini); one key does both. Then:

```bash
story make chapter-1.txt --thinker gemini --painter gemini
```

It stops for you each time:

1. **A limit for thinking.** The language model is paid for each answer. Before each one, the app works out the most it could cost and does not ask if that would pass your limit. It suggests $1.00; type another amount if you like.
2. **The price of the reference sheets.** Before it, you see the plan: how many pictures, who is in them and what each shows. A sheet fixes what someone looks like. Every character gets one, and so do places and things that are in more than one picture.
3. **A look at each sheet.** Type `o` to open it. Nothing is drawn from a sheet you did not approve.
4. **The price of the pictures.**
5. **The booklet,** one for paper and one for a screen.

At each stop you can also type what to change: "make the fox older", "more pictures in the middle", "draw picture 3 again, closer by". After that you see a new price. Return alone stops.

If you ask for nothing else, a new book gets a playful, colorful watercolor look: bright and warm, with lively characters in nearly every picture. Type another look at any stop and the book follows it. A story that already has a style keeps it.

The words in the booklet are always yours, to the letter: the model only says where each picture starts and ends. The [three marks](#the-words) work here too. The whole text is sent to the model that thinks, with the request not to store it. `--words 60` puts about 60 words with each picture instead of 40. `--session 2` is for the next chapter of the same story, named with `--story`, also if you wrote the first one in a [story file](#writing-a-story-file). It keeps the style, the characters and their approved sheets, and draws sheets only for who is new. The app does not let the model change the style or anyone with an approved sheet until you have typed something yourself in that run. After that it can, and you approve the new sheets.

Everything is saved as it is made. To go on after a stop, run the same command. Only the conversation is lost, with any change you asked for that was not drawn yet. If you edit the text after it was planned, give it another `--session` or `--story`.

To try real planning without paying for pictures, use `--thinker gemini --painter pretend`.

## Try the story file

```bash
story --painter pretend import examples/lantern-fox.toml
story --painter pretend approve lantern-fox fen odile
story --painter pretend draw lantern-fox 1
story --painter pretend book lantern-fox 1
```

This draws from a story file written by hand, and makes two files that need nothing else, not even the internet:

- `lantern-fox-1.html` is for paper. Open it in a browser and print it, landscape, on US Letter.
- `lantern-fox-1-screen.html` is for a phone or computer, one picture at a time. Turn the page with a swipe, the arrow keys or the buttons, and change the text size with A− and A+.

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

   `story prompts` ends each scene with this command ready to copy. It names the scene by its id instead of its number, so it stays right even if you add scenes in the meantime.

   Doing this again for the same scene adds an attempt; `story choose` goes back. If you edit the story file, import it and run `story prompts` again before making more pictures: `use` records the words as they are now.

4. When every scene has a picture, make the booklet:

   ```bash
   story book lantern-fox 1
   ```

## Pictures drawn by Gemini

1. Create a key in [Google AI Studio](https://aistudio.google.com/apikey) and turn on billing; there is no free tier for this model.
2. Store it. The command asks for the key and does not show it:

   ```bash
   story key set gemini
   ```

3. Use `story make`, as above. Or import and approve a story file, then name the painter when you draw:

   ```bash
   story draw lantern-fox 1 --scene 1 --painter gemini
   ```

`draw` shows the cost and asks before it spends. The estimate covers the picture and its sheets; the prompt and the model's thinking add a little, and the cost shown after each picture is worked out from what Google says it used. Nothing is retried by itself. If a message says a picture may have been charged, look at your usage in AI Studio before drawing it again.

The key is in your login Keychain, as `story-pictures`. macOS may ask for permission after the program is rebuilt. Delete the item in the Keychain Access app to remove the key. Requests ask Google not to store them.

## Adding, moving and removing scenes

Edit the story file and import it again. Every picture stays with its own scene, wherever that scene now stands.

A scene's number is its place in the file, so numbers change when you add scenes. `story scenes` shows which is which, with each scene's id and the state of its picture:

```
  1  and-the-little-flame   attempt 1/1    Fen lights his lantern at the edge of…
  2  yum                    no picture     Fen eats a plum.
  3  one-stone-two-stones   attempt 2/2    Fen hops across the stepping stones…
```

The id never changes by itself. Commands take either one: `--scene 3` or `--scene one-stone-two-stones`.

You do not have to write ids. Without them, the app knows a scene by its `moment` and `cue`, so change only one of the two at a time. If it cannot tell whether a scene is new or an edited old one that has pictures, it stops, changes nothing and tells you which id to add:

```toml
[[scenes]]
id = "one-stone-two-stones"
```

You can also give scenes ids of your own, with lowercase letters, digits and hyphens. The first time you do, leave the moments as they are and the pictures follow.

A scene that you take out of the file keeps its pictures, and gets them back if you put it back. No picture file is ever deleted.

In a library from before scenes had ids, the scene that was number 4 is called `old-4`. The first command that opens such a library converts it, and an older version of this app can then no longer open it.

## Commands

| Command | What it does |
|---|---|
| `story make <text> --thinker <thinker> --painter <painter>` | Makes a booklet from a plain text, with your yes at each stop. Run it again to go on. |
| `story key set gemini` | Stores the Gemini API key in the Keychain. |
| `story import <file>` | Loads a story and one session. Run it again after editing the file. |
| `story scenes <story> <session>` | Shows each scene's number, id and picture. |
| `story sheets <story> --painter <painter>` | Draws a reference sheet from its description for everyone and everything that has none. Add names to draw those, again if they have one. |
| `story approve <story> <subject>...` | Approves reference sheets and shows which file each one is. Nothing is drawn from an unapproved one. |
| `story prompts <story> <session>` | Shows the prompt and sheets for each scene with no picture yet. `--scene 2` shows one. |
| `story use <story> <session> <scene> <file>` | Uses a picture made in another app. |
| `story draw <story> <session> --painter <painter>` | Draws the scenes with no picture yet. `--scene 2` draws one again. |
| `story choose <story> <session> <scene> <attempt>` | Goes back to an earlier attempt. |
| `story book <story> <session>` | Makes the booklet for paper and the one for a screen. `--pictures-only` leaves out the words. |

`<scene>` is a number or an id.

Stories live in `~/Library/Application Support/story-pictures`. Change that with `--home` or `STORY_HOME`. Pretend pictures have their own library inside it, `pretend/`, which only `--painter pretend` opens.

## Writing a story file

See [examples/lantern-fox.toml](examples/lantern-fox.toml). Descriptions go into every prompt word for word. The app already asks for natural poses and clear feelings, and says that the sheets only show what everyone looks like, so `style` needs only the look of the pictures. Say what each character does and feels in the scene's `moment`; those words come first. A character needs a sheet; a place or thing can go by its description. A scene can have up to 4 characters, and up to 10 sheets for places and things. For real pictures, sheets must be PNG, JPEG or WebP. A later session only has to describe who is new. Changing a scene, a description or `style` marks the pictures made from the old words as outdated, and `style` counts for every scene in the story; a new version of the app does not. Put your own files in `books/`, which git ignores.

### The words

A scene can have a `text`: what you read while its picture is shown. The booklet then has the words beside or under the picture, instead of the cue that says when to turn the page. Write it between `'''` lines, where quotes and backslashes need no care:

```toml
text = '''
Fen held the lantern *high* and sang:

> Hop on the round one,
> hop on the flat.

And over he went.
'''
```

- A blank line starts a new paragraph. Other line breaks do not matter.
- `*stars*` give emphasis.
- Lines that start with `>` are set apart and keep their line breaks, for a song or a letter. A line with only `>` separates verses.

Everything else is printed as typed. These three marks come from Markdown, so they are easy to read in the file, and few enough that nothing else in a story is taken for one. The words never go into a prompt, so changing them does not make a picture outdated.

## Picture sizes

Your files and the saved pictures always keep their full size. The app makes smaller JPEG copies where size matters. One that is already small enough is used as it is.

| Copy | Longer side | At most | Why |
|---|---|---|---|
| Sheet sent to Gemini | 1,536 pixels | 1 MB | Gemini takes 20 MB in one request. The most a scene can have, 14 sheets, comes to under 19 MB; 4 characters and 3 places are at most 9.4 MB. Google reads every sheet as the same number of tokens, so a larger one costs the same and should add nothing. |
| Picture on paper | 2,400 pixels | 1.5 MB | At least 235 dots per inch at the full width of a US Letter page. |
| Picture on a screen | 1,600 pixels | 0.4 MB | Sharp on a phone or laptop, and 26 pictures stay under 15 MB. |

Google does not say what size of sheet is best, so 1,536 is our own choice. In a test, 26 pictures of 5 MB each made 22 MB for paper and 10 MB for a screen, in about 15 seconds.

## Checks

```bash
cargo xtask check
```
