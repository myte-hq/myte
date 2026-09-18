import { MyteEngine } from "@myte/engine"
import { Api, Engine } from "@myte/shared/"
import { readdirSync, readFileSync } from "fs"
import { join } from "path"

function env(key: string): string {
  const v = process.env[key]
  if (v === undefined) throw new Error(`Missing env var: ${key}`)
  return v
}

const config: Engine.Config = {
  providerChoice: env("PROVIDER") as Engine.ProviderChoice,
  baseUrl: env("PROVIDER_BASE_URL"),
  apiKey: env("PROVIDER_API_KEY"),
  modelId: env("PROVIDER_MODEL_ID"),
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
    ((v as any).type === "prompt" || (v as any).type === "engine" || (v as any).type === "end")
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
