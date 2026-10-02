import { expect, test } from "bun:test"

// `bun test` always runs Bun's own test runner, so the engine test suite is
// wrapped here: spawn `cargo test` and fail if it exits non-zero. The typegen
// tests are #[ignore]d in Rust, so this never rewrites files in shared/.
test(
  "engine: cargo test",
  async () => {
    const proc = Bun.spawn(["cargo", "test"], {
      cwd: `${import.meta.dir}/../engine`,
      stdout: "inherit",
      stderr: "inherit",
    })
    expect(await proc.exited).toBe(0)
  },
  // Bun's default 5s test timeout is too short for a cold cargo build.
  600_000,
)
