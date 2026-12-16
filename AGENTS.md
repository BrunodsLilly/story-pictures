# Repository guidelines

Rust core with ports and adapters. Three apps will share it: command line (now), web (axum), iPhone (SwiftUI over UniFFI).

## Layout
- `crates/` is the inside: `domain` (types, rules), `prompts`, `ports` (`driving` and `driven` traits), `usecases` (implements driving by calling driven). No disk, network, processes or environment, and no outside crates except `thiserror`.
- `adapters/driving/` calls driving ports and holds no logic: `cli` (binary `story`).
- `adapters/driven/` implements driven ports: `sqlite`, `files`, `html`, `gemini` (Nano Banana 3 over HTTPS), `keychain` (the API key on a Mac), `fakes`. They never use each other.
- `bootstrap` is the only crate that knows the driven adapters.
- `xtask` enforces all this. A new crate needs a line in `allowed()` in `xtask/src/main.rs`. `RESERVED` there keeps `ureq` to `gemini` and `security-framework` to `keychain`.

Not built yet: `pacing`, and the plan, check and page-photo steps; then `web`, `ffi` and `ios/`. Crate names have no `story-` prefix, and none may be called `core`.

## Rules that must hold
- Prompts come only from `prompts`, with descriptions word for word. Every scene is drawn from approved sheets, never from another scene.
- Sheets fix how the cast looks, never pose or expression; those come from the scene, whose own words win. Keep the fixed wording general: it must also suit a sleeping scene and one with only a place.
- Only the user's words (moment, subjects, style) make a picture outdated, not ours. To change the fixed wording in `prompts`, copy `CURRENT` into `EARLIER` first, and never edit an earlier one. If the layout changes too, keep the old layout for the earlier wordings.
- At most 4 characters, and 10 sheets for places and things, in one picture (`domain::cast`).
- Save the picture file first, then its record. Never overwrite a picture: a redo is a new attempt.
- The database stores picture names relative to the store, never full paths.
- Show the cost before spending. Changed scenes are reported, never redrawn by themselves.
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
