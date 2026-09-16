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

Engine types derive `ts_rs::TS` to generate TypeScript bindings. Each crate has a `tests/export_types.rs` file that calls `export_all()` on the public types. Running `cargo test` writes `.ts` files to the output directory configured by `TS_RS_EXPORT_DIR` (set in the environment or `.cargo/config.toml`).

The generated files land in `shared/engine/` and are consumed by the `@myte/shared` package so that up-to-date types are available in all dependants.
Use `bun typegen` workspace command to generate types. They are checked into source control.
