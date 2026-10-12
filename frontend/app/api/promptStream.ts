import type { Dm } from "@myte/shared"
import { API_BASE } from "~/env"

export function base(): string {
  return API_BASE
}

/** Interrupt the round in flight. Its prompt stream still ends with an `end` event. */
export async function interruptPrompt(sessionId: string) {
  const res = await fetch(`${base()}/sessions/${sessionId}/interrupt`, { method: "POST" })
  if (!res.ok) {
    const body = await res.json().catch(() => null)
    throw new Error(body?.error ?? `interrupt failed: HTTP ${res.status}`)
  }
}

export async function runPrompt(opts: {
  sessionId: string
  reply: Dm.Reply
  signal: AbortSignal
  onEvent: (ev: Dm.StreamEvent) => void
}) {
  const res = await fetch(`${base()}/sessions/${opts.sessionId}/prompt`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(opts.reply),
    signal: opts.signal,
  })
  if (!res.ok || !res.body) {
    const body = await res.json().catch(() => null)
    throw new Error(body?.error ?? `prompt failed: HTTP ${res.status}`)
  }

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

      const ev = JSON.parse(data) as Dm.StreamEvent
      if (ev.type == "end") sawEnd = true
      opts.onEvent(ev)
    }
  }
  if (!sawEnd) throw new Error("stream ended without a terminal event")
}
