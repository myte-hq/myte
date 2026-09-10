import { DmEngine } from "../../dist/debug/engine/index.js"
import type { Campaign } from "@myte/shared/engine/Campaign"
import type { Transcript } from "@myte/shared/engine/Transcript"
import type { PromptInput } from "@myte/shared/engine/PromptInput"
import assert from "node:assert/strict"
import test from "node:test"
import { Config } from "@myte/shared/engine/Config.js"

test("harness constructs with config", async () => {
  const config: Config = {
    baseUrl: "https://ollama.com",
    apiKey: "no",
    modelId: "glm-5.2:cloud",
    providerChoice: "ollama",
  }

  const engine = new DmEngine(config)
  engine.addTemplate("preamble/lore_assistant", "you are a snek");

  assert.ok(engine)

  const history: Transcript = { messages: [] };
  const campaign: Campaign = {} as unknown as Campaign;
  const input: PromptInput = {
    type: 'lore',
    message: "hello world!"
  };

  const stream = await engine.streamPrompt(input, history, campaign);

  for await (const event of stream) {
    console.log(event);
  }
})
