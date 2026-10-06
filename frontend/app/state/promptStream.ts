import { Api, type Engine } from "@myte/shared"
import { match } from "ts-pattern"

export type StreamStatus =
  | { type: "ready" }
  | { type: "working" }
  | { type: "thinking" }
  | { type: "typing" }
  | { type: "waiting" }
  | { type: "error"; message: string }

function statusFromEvent(ev: Engine.PromptEvent): StreamStatus {
  return match(ev)
    .with({ type: "textDelta" }, () => ({ type: "typing" }) as StreamStatus)
    .with({ type: "reasoningDelta" }, () => ({ type: "thinking" }) as StreamStatus)
    .with({ type: "toolCall" }, () => ({ type: "waiting" }) as StreamStatus)
    .otherwise(() => ({ type: "working" }))
}

export type WorkerInfo = {
  name: string
  title: string
  parentId: Engine.WorkerId | null
}

export class PromptStreamState {
  transcript: Engine.Message[] = []
  streaming = new Map<Engine.WorkerId | null, Engine.Message[]>()
  status: StreamStatus = { type: "ready" }
  private pending = Api.createPendingToolState()
  private generation = 0
  private version = 0
  private listeners = new Set<() => void>()
  private workers = new Map<Engine.WorkerId, WorkerInfo>()

  readonly subscribe = (fn: () => void) => {
    this.listeners.add(fn)
    return () => this.listeners.delete(fn)
  }
  readonly getVersion = () => this.version
  private emit() {
    this.version++
    this.listeners.forEach((l) => l())
  }

  readonly statusText = () =>
    match(this.status)
      .with({ type: "ready" }, () => "Ready")
      .with({ type: "working" }, () => "Working...")
      .with({ type: "thinking" }, () => "Thinking...")
      .with({ type: "typing" }, () => "Typing...")
      .with({ type: "waiting" }, () => "Waiting...")
      .with({ type: "error" }, () => "Error")
      .exhaustive()

  readonly activeWorkerCount = () => this.workers.size

  isStreaming() {
    return this.status.type !== "ready" && this.status.type !== "error"
  }

  begin(text: string): number | null {
    if (this.isStreaming() || !text.trim()) return null
    const gen = ++this.generation

    this.pending.clear()
    this.streaming.clear()
    // Local echo of the newest user message - replaced with the backend's authorative copy on end.
    this.streaming.set(null, [{ type: "user", content: [{ type: "text", text }] }])
    this.status = { type: "working" }
    this.emit()

    return gen
  }

  onEvent(event: Engine.EnginePromptEvent, gen: number) {
    if (gen !== this.generation || !this.isStreaming()) return
    match(event)
      .with({ type: "prompt" }, ({ ev, workerId }) => {
        if (workerId === null) this.status = statusFromEvent(ev)
        let msgs = this.streaming.get(workerId)
        if (!msgs) this.streaming.set(workerId, (msgs = []))
        Api.accumulatePromptEvent(ev, msgs, this.pending)
      })
      .with({ type: "engine" }, ({ ev }) => {
        match(ev)
          .with({ type: "workerStart" }, (w) => {
            this.workers.set(w.id, { name: w.name, title: w.title, parentId: w.parentId })
          })
          .with({ type: "workerEnd" }, (w) => {
            this.workers.delete(w.id)
          })
          .with({ type: "command" }, ({ record }) => {
            // this.commandLog.set(record.cmd_id, record)
          })
          .exhaustive()
      })
      .with({ type: "end" }, ({ output }) => this.commit(output))
      .with({ type: "failed" }, ({ message }) => {
        // Keep the folded partial transcript visible; the next begin()
        // replaces it. The engine salvaged campaign mutations and finished
        // worker transcripts in `partial` — nothing to fold here.
        this.status = { type: "error", message }
      })
      .exhaustive()
    this.emit()
  }

  private commit(output: Engine.PromptOutput) {
    this.pending.clear()
    this.streaming.clear()
    this.transcript.push(...output.newMessages)
    this.status = { type: "ready" }
  }

  cancel() {
    this.generation++
    this.streaming.clear()
    this.pending.clear()
    this.status = { type: "ready" }
    this.emit()
  }

  fail(message: string, gen: number) {
    if (gen !== this.generation) return
    this.streaming.clear()
    this.pending.clear()
    this.status = {
      type: "error",
      message,
    }
    this.emit()
  }

  hydrate(messages: Engine.Message[]) {
    if (this.isStreaming()) return
    this.transcript = messages
    this.emit()
  }

  view(): Engine.Message[] {
    return [...this.transcript, ...(this.streaming.get(null) ?? [])]
  }
}
