import { MyteEngine } from "@myte/engine"
import { Api, Engine } from "@myte/shared/"
import { readdirSync, readFileSync } from "fs"
import { join } from "path"

function env(...keys: string[]): string {
  for (const key of keys) {
    const v = process.env[key]
    if (v !== undefined) return v
  }
  throw new Error(`Missing env var: none of [${keys.join(", ")}] is set`)
}

const config: Engine.Config = {
  providerChoice: env("PROVIDER") as Engine.ProviderChoice,
  baseUrl: env("PROVIDER_BASE_URL", "BASE_URL"),
  apiKey: env("PROVIDER_API_KEY", "API_KEY"),
  masterModelId: env("PROVIDER_MASTER_MODEL_ID", "MASTER_MODEL_ID", "PROVIDER_MODEL_ID", "MODEL_ID"),
  workerModelId: env("PROVIDER_WORKER_MODEL_ID", "WORKER_MODEL_ID", "PROVIDER_MODEL_ID", "MODEL_ID"),
  scoutModelId: env(
    "PROVIDER_SCOUT_MODEL_ID",
    "SCOUT_MODEL_ID",
    "PROVIDER_WORKER_MODEL_ID",
    "WORKER_MODEL_ID",
    "PROVIDER_MODEL_ID",
    "MODEL_ID",
  ),
}

export const engine = new MyteEngine(config)

// Dumb test setup: register all template file names from the engine
// templates directory with placeholder content so Tera does not error
// on "template not found" during prompt rendering.
const templatesDir = join(import.meta.dir, "../../engine/templates")
for (const path of readdirSync(templatesDir, { recursive: true })) {
  if (typeof path !== "string" || !path.endsWith(".md")) continue

  const templateName = path.replaceAll("\\", "/")
  engine.addTemplate(templateName, readFileSync(join(templatesDir, path), "utf-8"))
}

function isPromptEvent(v: unknown): v is Engine.EnginePromptEvent {
  return (
    typeof v === "object" &&
    v !== null &&
    "type" in v &&
    ((v as any).type === "prompt" ||
      (v as any).type === "engine" ||
      (v as any).type === "end" ||
      (v as any).type === "failed")
  )
}

export async function* typedStream(
  s: import("@myte/engine").MyteStream,
): AsyncGenerator<Engine.EnginePromptEvent> {
  for await (const raw of s) {
    if (!isPromptEvent(raw)) continue // or throw
    yield raw
  }
}
