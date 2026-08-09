import { DmCampaign, DmHarness, DmHistory, DmPromptMode, DmProviderChoice, type DmConfig } from "../../dist/debug/engine/index.js"
import assert from "node:assert/strict"
import test from "node:test"

test("harness constructs with config", async () => {
  const config: DmConfig = {
    baseUrl: "https://ollama.com",
    apiKey: "no",
    modelId: "glm-5.2:cloud",
    providerChoice: DmProviderChoice.Ollama,
  }

  const harness = new DmHarness(config)
  harness.addTemplate("preamble/lore_assistant", "you are a snek");

  assert.ok(harness)

  const history = new DmHistory();
  const campaign = new DmCampaign();
  const mode = DmPromptMode.Lore;
  const prompt = "hello world!";

  const stream = await harness.promptStreaming(history, campaign, mode, prompt);

  for await (const event of stream) {
    console.log(event);
  }
})
