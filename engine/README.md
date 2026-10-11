# Myte Engine

> An experimental game engine and multiplatform app
> providing interactive text adventures
> driven by an LLM-backed "dungeon master".

## Architecture

```
myte_core   game state, commands, lore, story
    │
myte_dm     LLM driven game engine built on rig
    │
    ├── myte_node   napi bindings for Node.js backend
    └── myte_tui    terminal UI for local testing
```

## Crates

| Crate | Type | Summary |
| ------- | ---- | ------- |
| `myte_core` | Library | Campaign state, commands and game logic |
| `myte_dm` | Library | LLM-driven dungeon master built on `rig` |
| `myte_node` | Node-compatible cdylib | napi bindings for Node.js backend |
| `myte_tui` | Binary | Terminal UI for local testing |

## Exporting types

Engine types derive `ts_rs::TS` to generate TypeScript bindings. Each crate has a `tests/export_types.rs` file that calls `export_all()` on the public types. These tests are marked `#[ignore]`, so plain `cargo test` does not rewrite the bindings.

The generated files land in `shared/types/` (configured via `TS_RS_EXPORT_DIR` in `.cargo/config.toml`). Each derive sets `#[ts(export_to = "core/")]` or `#[ts(export_to = "dm/")]`, so the files of each crate go to their own subdirectory. The files are consumed by the `@myte/shared` package so that up-to-date types are available in all dependants.
Use `bun run typegen` to generate types. It runs the ignored export tests, regenerates the barrels, and formats the files with prettier. The bindings are checked into source control.
