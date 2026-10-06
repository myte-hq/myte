import type { Engine } from "@myte/shared"
import { API_BASE } from "~/env"

export function base(): string {
  return API_BASE
}

export async function runPrompt(opts: {
  sessionId: string
  message: string
  signal: AbortSignal
  onEvent: (ev: Engine.EnginePromptEvent) => void
}) {
  const res = await fetch(`${base()}/sessions/${opts.sessionId}/prompt`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ message: opts.message }),
    signal: opts.signal,
  })
  if (!res.ok || !res.body) throw new Error(`prompt failed: HTTP ${res.status}`)

  const reader = res.body.getReader()
  const decoder = new TextDecoder()
  let buf = ""
  let sawEnd = false

  for (;;) {
    const { value, done } = await reader.read()
    if (done) break
    buf += decoder.decode(value, { stream: true })
    let i: number
    // Frames are "\n\n"-terminated and can split across reads; keep the remainder
    while ((i = buf.indexOf("\n\n")) >= 0) {
      const frame = buf.slice(0, i)
      buf = buf.slice(i + 2)

      const data = frame
        .split("\n")
        .filter((l) => l.startsWith("data:"))
        .map((l) => l.slice(5).trim())
        .join("\n")
      if (!data) continue

      const ev = JSON.parse(data) as Engine.EnginePromptEvent
      if (ev.type == "end" || ev.type == "failed") sawEnd = true
      opts.onEvent(ev)
    }
  }
  if (!sawEnd) throw new Error("stream ended without a terminal event")
}
