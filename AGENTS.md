# Repository guidelines

Rust core with ports and adapters. Three apps will share it: command line (now), web (axum), iPhone (SwiftUI over UniFFI).

## Layout
- `crates/` is the inside: `domain` (types, rules), `prompts`, `ports` (`driving` and `driven` traits), `usecases` (implements driving by calling driven). No disk, network, processes or environment, and no outside crates except `thiserror`.
- `adapters/driving/` calls driving ports and holds no logic: `cli` (binary `story`).
- `adapters/driven/` implements driven ports: `sqlite`, `files`, `html`, `fakes`. They never use each other.
- `bootstrap` is the only crate that knows the driven adapters.
- `xtask` enforces all this. A new crate needs a line in `allowed()` in `xtask/src/main.rs`.

Not built yet: the `gemini` adapter, `pacing`, and the plan, check and page-photo steps; then `web`, `ffi` and `ios/`. Crate names have no `story-` prefix, and none may be called `core`.

## Rules that must hold
- Prompts come only from `prompts`, with descriptions word for word. Every scene is drawn from approved sheets, never from another scene.
- At most 4 characters and 14 sheets in one picture (`domain::cast`).
- Save the picture file first, then its record. Never overwrite a picture: a redo is a new attempt.
- The database stores picture names relative to the store, never full paths.
- Show the cost before spending. Changed scenes are reported, never redrawn by themselves.
- Ports are plain blocking calls, one scene per call. No callbacks, no async: UniFFI and progress both rely on it.
- API keys, book text, sheets and pictures never go in git. `books/` is ignored.

## Working here
- Run `cargo xtask check` before every commit (dependency rules, format, clippy, tests).
- A new adapter for `Library` or `PictureStore` must pass `ports::contract` (feature `testing`).
- Database changes: add a migration to `MIGRATIONS`, never edit a shipped one.
- Tests use `fakes` and must never call a paid API.
