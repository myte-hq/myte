# Myte Project

The myte project is a `bun` workspace.

To quickly develop, use the shorthand scripts defined in `package.json`, e.g. `bun docs`:

Script                  | Summary                                                                                                               
---                     | ---
`run-frontend`          | Run the frontend in local debug mode.
`run-backend`           | Run the backend in local debug mode.
`run-tui`               | Run the TUI engine debugger / toy backend implementation.
`build-harness-debug`   | Build the engine's `myte_node` project as a Node add-on, debug mode.
`build-harness-release` | Build the engine's `myte_node` project as a Node add-on, release mode.
`build-docs`            | Build the engine documentation.
`open-docs`             | Build the engine documentation, and open it in your browser.
`typegen`               | Build the engine's generated TypeScript bindings to `shared/`, used by backend and frontend.
`templates`             | Prints a list of all the agent context templates the engine currently expects from each backend in order to function.
`bacon`                 | Shorthand to run `bacon` utility for observing engine compiler errors and warnings.

File/directory       | Summary
---                  | ---
**engine**/          | The game engine, its bindings and its debugging TUI.
**backend**/         | The `hono` backend service, implementing user and game session management as an API.
**frontend**/        | The `react-router` SSR-enabled frontend as the primary user interface of myte.
**node_modules**/    | One shared `node_modules` for all dependencies across `bun` projects in the workspace; ignored by source control always.
**scripts**/         | Various workspace scripts written in TypesScript
AGENTS.md            | Various workspace scripts written in TypesScript
README.md            | This file
bun.lock             | Bun package lock file
flake.lock           | Nix flake package lock file - for using Nix/NixOS as dev environment
flake.nix            | Nix flake configuration file
package.json         | Bun workspaces and scripts definition
