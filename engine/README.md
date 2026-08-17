# Myte Engine

> An experimental game engine and multiplatform app
> providing interactive text adventures
> driven by an LLM-backed "dungeon master".

## Architecture

```
myte_core   game state, commands, lore, story
    │
myte_dm     LLM agent harness built on rig
    │
    ├── myte_node   napi bindings for Node.js backend
    └── myte_tui    terminal UI for local testing
```

`myte_core` defines game state and the command system.
`myte_dm` wraps that state in an LLM agent harness that can read and modify campaigns via tool calls.
`myte_node` and `myte_tui` are two frontends for the same harness.

## Workspace map

| Package | Type | Summary |
| ------- | ---- | ------- |
| `myte_core` | Library | Campaign state, commands and game logic |
| `myte_dm` | Library | Custom agent harness driven by `rig` |
| `myte_node` | Library | Bindings for using `myte_dm` as a Node.js plugin |
| `myte_tui` | Binary | Terminal UI for testing and debugging the harness |

## Core concepts (`myte_core`)

### Campaign

`Campaign` is the top-level state blob. It is cheap to clone and passed by value across the harness boundary. A campaign contains:

- `title` — display name
- `meta: Metadata` — DM steering: genre, pitch, voice, rules
- `lore: Lorebook` — worldbuilding entries
- `story: Story` — chapters and scenes

The `Campaign` is currently a stub and is to be expanded as the prototype evolves.

### Commands

A `Command` is a typed function that queries or modifies a campaign. Commands implement the `Command` trait with strongly typed `Args` (serde + JSON schema). The `CommandRegistry` stores commands by name and dispatches them from deserialized JSON, which is how the LLM calls them as tools.

`CommandRegistry::new_default()` ships with all built-in commands. Use `register()` to add custom commands.

### Lorebook

`Lorebook` holds typed catalogs for lore entries. Each `Catalog<T>` is an `IndexMap` keyed by `Id<T>`. The custom serde format serializes a catalog as a flat array of `{ id, ...fields }` objects.

`Id<T>` is an opaque string identifier with a phantom marker type. This prevents mixing IDs across entity types at compile time. Call `Id::mint()` to generate a new 6-character nanoid.

### Story

The story structure segments what has happened so far in the campaign into roughly scene-sized chunks that can be fed into agent context at different detail levels depending on age. This is essentially long-term fuzzy memory, avoiding the need to keep full LLM transcript history for the campaign duration. The DM documents story beats and actions onto this story timeline.

`Story` contains a `Vec<Chapter>`. Each `Chapter` contains a `Vec<Scene>`. Scenes and chapters are can be looked up by index. The "active" chapter or scene is always the last entry in its registry. `Story::default()` creates a single placeholder "Pilot" chapter.

## DM harness (`myte_dm`)

### Harness

`Harness` is the central type. It holds:

- a `ProviderBackend` connection to an LLM provider
- a `CommandRegistry` for dispatch
- a `Tera` template engine for rendering persona prompts
- a `Config` with provider settings and model ID

The harness does not track sessions, turns, or conversation history. The caller passes all necessary state as arguments to each prompt call.

### Prompting

A `Prompt` bundles a `PromptMode`, input text, a `Transcript` of history, and a `Campaign` snapshot. The mode selects which agent persona runs:

| Mode | Persona | Purpose |
| ---- | ------- | ------- |
| `Lore` | Lore Assistant | Worldbuilding and campaign edits; does not advance the story |
| `Action` | Action Assistant | Helps the player decide on a valid action for the current turn |
| `Dungeon` | Dungeon Master | Resolves a player turn; full toolkit for campaign and story edits |

`stream_prompt()` returns a `PromptStream` that emits `PromptEvent` variants incrementally. `prompt()` awaits the full result and returns a `PromptOutput`.

`PromptEvent` is a tagged union covering text deltas, reasoning deltas, tool call lifecycle, tool execution, engine command output, and stream end. When the `End` event arrives, drop the accumulated stream state and append `new_messages` from the `PromptOutput` to the full history. The stream events do not carry full detail.

`PromptOutput` contains:

- `new_messages` — transcript of all messages from this agent run
- `campaign` — the modified campaign, if the agent changed it
- `action` — a committed character action (used by the Action Assistant mode)

### Persona system

A `Persona` describes an agent configuration: a name, a preamble template, context document templates, a set of tools, and optional worker sub-agents. `Persona::render()` compiles templates against a Tera context (with the campaign injected) to produce a `PersonaRender`. `PersonaRender::build_agent()` constructs a `rig` `Agent` with the rendered preamble, context documents, and tools.

Worker sub-agents are themselves `Persona` instances. When built, each worker becomes a `rig` agent exposed as a tool to the parent. The `workers` module is currently empty.

Persona factories live in `persona/masters.rs`. Each factory returns a `Persona` with a preamble template reference and a set of commands.

### Provider backend

`ProviderBackend` is an enum over supported LLM providers that can be expanded as the project evolves. It abstracts over `rig`'s generic provider types so the harness can switch backends at runtime via `Config`. Each variant delegates to a generic `prompt_with` or `stream_with` helper.

In streaming mode, the harness interleaves engine command output with LLM stream events. A channel carries `CommandOutput` entries from tool execution. The stream filter drains pending entries before each LLM event so command output appears in the right order.

### Tools

`ToolContext` wraps a campaign in `Arc<Mutex<>>` and tracks whether it was modified. `CmdTool<T>` adapts any `Command` into a `rig` `Tool`. When the LLM calls a tool, `CmdTool` retrieves the `ToolContext` from `rig`'s `ToolCallExtensions` and runs the command against the campaign. If the command mutates the campaign, the modified flag is set. After the stream ends, `take_campaign_if_modified()` returns the updated campaign.

### Transcript

`Transcript` is a `Vec<Message>` mirroring `rig`'s message type with simpler, TS-compatible variants. It supports text, tool calls, tool results, and reasoning content. Multimedia content is dropped on inbound conversion from `rig` but the model retains all data necessary to feed messages back into `rig` for a follow-up prompt. Multimedia can be implemented later when there is a proper strategy for how to handle it.

## Templates

Tera templates provide the LLM context for each persona. The harness loads templates by name via `add_template()`. Persona preamble and context documents reference templates by name (e.g. `"preamble/dungeon-master.md"`). Refer to the source code of [masters.rs](./myte_dm/src/persona/masters.rs) and [workers.rs](./myte_dm/src/persona/workers.rs) to see what template names the engine expects.

The `templates/preamble/` directory contains the stock preamble files. The TUI loads all files under `templates/` at startup via `WalkDir`.

Templates receive a Tera context with the current `campaign` object injected.

## Node bindings (`myte_node`)

`myte_node` exposes the harness as a napi plugin. `DmHarness` wraps `Harness` and exposes `prompt()`, `stream_prompt()`, and `add_template()` to JavaScript. `DmEventStream` wraps the `PromptStream` as an async iterator.

Function arguments and return types use `serde_json::Value` at the napi boundary with `#[napi(ts_arg_type = "...")]` annotations to surface the generated TypeScript types. This keeps the JS API fully typed without napi-specific derive macros on every engine type.

## Terminal UI (`myte_tui`)

A ratatui-based terminal app for local testing. It manages a `Session` that tracks rounds and turns, each holding a campaign snapshot and separate chat histories for edit and play modes.

The TUI loads templates from `templates/`, constructs a `Harness`, and streams prompt events through a tokio channel. Input handling maps crossterm key events to `UserAction` variants. The render module handles text wrapping and markdown formatting.

The TUI is meant as a reference implementation for the gameplay loop, as well as a utility for debugging and testing, since it is much faster to iterate on than a full web application.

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
npm run build          # debug build to ../../dist/debug/engine
npm run build:release  # release build to ../../dist/release/engine
```

## Exporting types

Engine types derive `ts_rs::TS` to generate TypeScript bindings. Each crate has a `tests/export_types.rs` file that calls `export_all()` on the public types. Running `cargo test` writes `.ts` files to the output directory configured by `TS_RS_EXPORT_DIR` (set in the environment or `.cargo/config.toml`).

The generated files land in `types/engine/` and are consumed by the `@myte/types` package. `myte_node` prepends a header (`dts-header.d.ts`) that re-exports the relevant types so the napi-generated `index.d.ts` references them by name.
