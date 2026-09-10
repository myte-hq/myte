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

`myte_core` defines game state and the command system.
`myte_dm` wraps that state in an LLM-driven game engine that can read and modify campaigns via tool calls.
`myte_node` and `myte_tui` are two frontends for the same engine.

## Workspace map

| Package | Type | Summary |
| ------- | ---- | ------- |
| `myte_core` | Library | Campaign state, commands and game logic |
| `myte_dm` | Library | LLM-driven dungeon master built on `rig` |
| `myte_node` | Library | napi bindings for Node.js backend |
| `myte_tui` | Binary | Terminal UI for local testing |

## Building

Command shorthands are also available in the project-level [package.json](../package.json).

```bash
# Build all crates
cargo build

# Generate rustdoc for project crates
# (`--no-deps` avoids clutter in the doc sidebar)
cargo doc --no-deps --workspace --open

# Run the TUI (requires env vars: BASE_URL, API_KEY, MODEL_ID, PROVIDER)
cargo run -p myte_tui
```

### Node bindings

```bash
cd myte_node
npm run build  
npm run build:release
```

## Exporting types

Engine types derive `ts_rs::TS` to generate TypeScript bindings. Each crate has a `tests/export_types.rs` file that calls `export_all()` on the public types. Running `cargo test` writes `.ts` files to the output directory configured by `TS_RS_EXPORT_DIR` (set in the environment or `.cargo/config.toml`).

The generated files land in `shared/engine/` and are consumed by the `@myte/shared` package so that up-to-date types are available in all dependants.
Use `bun typegen` workspace command to generate types. They are checked into source control.
