import { MyteHarness } from "@myte/harness"
import { Api, Dm } from "@myte/shared"
import { readdirSync, readFileSync } from "fs"
import { join } from "path"

function env(...keys: string[]): string {
  for (const key of keys) {
    const v = process.env[key]
    if (v !== undefined) return v
  }
  throw new Error(`Missing env var: none of [${keys.join(", ")}] is set`)
}

const THINKING: readonly Dm.Thinking[] = [
  "default",
  "off",
  "minimal",
  "low",
  "medium",
  "high",
  "xhigh",
  "max",
]

function thinking(...keys: string[]): Dm.Thinking {
  for (const key of keys) {
    const v = process.env[key]
    if (v === undefined) continue
    if (!THINKING.includes(v as Dm.Thinking)) {
      throw new Error(`Invalid ${key}: "${v}" is not one of [${THINKING.join(", ")}]`)
    }
    return v as Dm.Thinking
  }
  return "default"
}

const config: Dm.Config = {
  provider_choice: env("PROVIDER") as Dm.ProviderChoice,
  base_url: env("PROVIDER_BASE_URL", "BASE_URL"),
  api_key: env("PROVIDER_API_KEY", "API_KEY"),
  master_model_id: env(
    "PROVIDER_MASTER_MODEL_ID",
    "MASTER_MODEL_ID",
    "PROVIDER_MODEL_ID",
    "MODEL_ID",
  ),
  worker_model_id: env(
    "PROVIDER_WORKER_MODEL_ID",
    "WORKER_MODEL_ID",
    "PROVIDER_MODEL_ID",
    "MODEL_ID",
  ),
  scout_model_id: env(
    "PROVIDER_SCOUT_MODEL_ID",
    "SCOUT_MODEL_ID",
    "PROVIDER_WORKER_MODEL_ID",
    "WORKER_MODEL_ID",
    "PROVIDER_MODEL_ID",
    "MODEL_ID",
  ),
  master_thinking: thinking(
    "PROVIDER_MASTER_THINKING",
    "MASTER_THINKING",
    "PROVIDER_THINKING",
    "THINKING",
  ),
  worker_thinking: thinking(
    "PROVIDER_WORKER_THINKING",
    "WORKER_THINKING",
    "PROVIDER_THINKING",
    "THINKING",
  ),
  scout_thinking: thinking(
    "PROVIDER_SCOUT_THINKING",
    "SCOUT_THINKING",
    "PROVIDER_WORKER_THINKING",
    "WORKER_THINKING",
    "PROVIDER_THINKING",
    "THINKING",
  ),
}

export const harness = new MyteHarness(config)

// Dumb test setup: register every template file of the engine templates directory.
// TODO: Source templates from the database.
// TODO: docs/session.md describes the TUI. Register a backend version over it.
const templatesDir = join(import.meta.dir, "../../engine/templates")
for (const path of readdirSync(templatesDir, { recursive: true })) {
  if (typeof path !== "string" || !path.endsWith(".md")) continue

  const templateName = path.replaceAll("\\", "/")
  harness.addTemplate(templateName, readFileSync(join(templatesDir, path), "utf-8"))
}

function isPromptEvent(v: unknown): v is Dm.StreamEvent {
  return (
    typeof v === "object" &&
    v !== null &&
    "type" in v &&
    ((v as any).type === "prompt" || (v as any).type === "harness" || (v as any).type === "end")
  )
}

export async function* typedStream(
  s: import("@myte/harness").MyteStream,
): AsyncGenerator<Dm.StreamEvent> {
  for await (const raw of s) {
    if (!isPromptEvent(raw)) continue // or throw
    yield raw
  }
}
