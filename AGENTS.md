# Repository guidelines

Rust core with ports and adapters. Three apps will share it: command line (now), web (axum), iPhone (SwiftUI over UniFFI).

## Layout
- `crates/` is the inside: `domain` (types, rules, matching scenes, reading the marks in the words), `prompts`, `ports` (`driving` and `driven` traits), `person` (the driving ports only a person may use), `usecases` (implements driving by calling driven). No disk, network, processes or environment, and no outside crates except `thiserror`.
- `adapters/driving/` calls driving ports and holds no logic: `cli` (binary `story`).
- `adapters/driven/` implements driven ports: `sqlite`, `files`, `html` (one page for paper, one for a screen), `shrink` (smaller copies of pictures), `gemini` (Nano Banana 3 over HTTPS), `keychain` (the API key on a Mac), `fakes`. They never use each other.
- `bootstrap` is the only crate that knows the driven adapters.
- `xtask` enforces all this. A new crate needs a line in `allowed()` in `xtask/src/main.rs`. `RESERVED` there keeps `ureq` to `gemini`, `security-framework` to `keychain` and `image` to `shrink`.

Not built yet: `pacing`, and the plan, check and page-photo steps; then `web`, `ffi` and `ios/`. Crate names have no `story-` prefix, and none may be called `core`.

## Only a person may spend or approve
- `DrawScenes::draw` paints only what a person accepted the cost of, with `AcceptCost`. The yes holds for one quote: its scenes by id, and for each the prompt, the sheets, the painter and the price. If any of these is different when drawing, nothing is sent and a new quote is needed. Free pictures go the same way; a screen may then say yes without asking.
- A yes pays for each scene once. It is used up just before the request is made, whatever comes of it, so a failed request always needs a new yes, even when it was surely free. A failure before that, such as a sheet that cannot be opened, leaves the yes standing.
- Quotes live in memory, in `usecases::Quotes`, and end with the app. Keep one `App` running between the quote and the drawing: do not start one for each request.
- `ApproveSheets::approve` names the picture the person looked at, and fails if the subject has another by now.
- The ports in `person` (accept a cost, approve a sheet, store the key) are called only because a person acted. Everything in `ports::driving` is safe to hand to an agent as a tool; a new port that can spend, approve or touch the key belongs in `person`. The crate that will run the agent is to be called `agent`: `xtask` already limits it to `domain` and `ports`, so it cannot reach `person`. Never loosen that line, and never hand it `bootstrap::Person`.
- `story draw --yes` and `story approve` count as the person's own word. The lock cannot tell who types, so do not give an agent a shell that can run `story`.

## Rules that must hold
- Prompts come only from `prompts`, with descriptions word for word. Every scene is drawn from approved sheets, never from another scene.
- Sheets fix how the cast looks, never pose or expression; those come from the scene, whose own words win. Keep the fixed wording general: it must also suit a sleeping scene and one with only a place.
- Pictures belong to a scene's id, never to its number, which is only its place now. `domain::match_scenes` finds a written scene among the saved ones. When it cannot be sure and a picture is at stake, it fails and nothing is saved: never make it guess. Anything that may run later, such as a suggested `story use` or the steps after a plan, names the scene by id.
- A scene that leaves the story keeps its attempts and files.
- The words read aloud (`Scene::text`) never go into a prompt. `domain::words` is the only reader of their marks; adapters get blocks and escape them.
- Only the user's words (moment, subjects, style) make a picture outdated, not ours. To change the fixed wording in `prompts`, copy `CURRENT` into `EARLIER` first, and never edit an earlier one. If the layout changes too, keep the old layout for the earlier wordings.
- At most 4 characters, and 10 sheets for places and things, in one picture (`domain::cast`).
- Save the picture file first, then its record. Never overwrite a picture: a redo is a new attempt.
- Saved pictures and sheets are never made smaller. Copies are, when sent or put in a booklet, through the `Shrinker` port. The limit for a sheet is in `gemini`, those for booklets in `usecases::booklet`, and the reasons in the README.
- The database stores picture names relative to the store, never full paths.
- Show the cost before spending, from the `DrawPlan` itself and never from what an agent says about it. Changed scenes are reported, never redrawn by themselves.
- Never retry a paid request automatically. An error message says whether the request may have been charged; only a failed connection or an HTTP error is sure to be free.
- Pretend and real pictures live in separate libraries, and only `bootstrap` decides which: `--painter pretend` opens the pretend one, anything else the real one. Suggested commands carry `--painter pretend` when it was given.
- No painter is assumed. Without `--painter` the use cases have none, so nothing can be spent.
- A picture made by hand in another app follows the rules of drawing: the same prompt, approved sheets and limits. It is copied in as a new attempt with the model `by hand`, the current prompt and no cost. The user's file is never moved or changed.
- Prices, limits and the API's shape come from Google's docs. They sit in named constants in `gemini` with the link and the date checked; update the date when you recheck.
- Ports are plain blocking calls, one scene per call. No callbacks, no async: UniFFI and progress both rely on it.
- The API key travels as `domain::ApiKey`, which cannot be printed, and is kept by a `KeyStore`. It never goes in arguments, environment variables, messages, logs or the database. The core knows nothing of the Keychain: the iPhone app will bring its own `KeyStore`.
- API keys, book text, sheets and pictures never go in git, except the made-up ones in `examples/`. `books/` is ignored.

## Working here
- Run `cargo xtask check` before every commit (dependency rules, format, clippy, tests).
- A new adapter for `Library` or `PictureStore` must pass `ports::contract` (feature `testing`).
- Database changes: add a migration to `MIGRATIONS`, never edit a shipped one.
- Tests use `fakes` and must never call a paid API, the real Keychain or the real library. `gemini::stand_in` (feature `testing`) plays Google on a local port.
