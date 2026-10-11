import { Api, type Dm } from "@myte/shared"
import { match } from "ts-pattern"

export type StreamStatus =
  | { type: "ready" }
  | { type: "working" }
  | { type: "thinking" }
  | { type: "typing" }
  | { type: "waiting" }
  | { type: "error"; message: string }

function statusFromEvent(ev: Dm.PromptEvent): StreamStatus {
  return match(ev)
    .with({ type: "text_delta" }, () => ({ type: "typing" }) as StreamStatus)
    .with({ type: "reasoning_delta" }, () => ({ type: "thinking" }) as StreamStatus)
    .with({ type: "tool_call" }, () => ({ type: "waiting" }) as StreamStatus)
    .otherwise(() => ({ type: "working" }))
}

export type WorkerInfo = {
  name: string
  title: string
  parent_id: Dm.WorkerId | null
}

export class PromptStreamState {
  transcript: Dm.Message[] = []
  streaming = new Map<Dm.WorkerId | null, Dm.Message[]>()
  status: StreamStatus = { type: "ready" }
  private pending = Api.createPendingToolState()
  private generation = 0
  private version = 0
  private listeners = new Set<() => void>()
  private workers = new Map<Dm.WorkerId, WorkerInfo>()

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

  onEvent(event: Dm.HarnessPromptEvent, gen: number) {
    if (gen !== this.generation || !this.isStreaming()) return
    match(event)
      .with({ type: "prompt" }, ({ ev, worker_id }) => {
        if (worker_id === null) this.status = statusFromEvent(ev)
        let msgs = this.streaming.get(worker_id)
        if (!msgs) this.streaming.set(worker_id, (msgs = []))
        Api.accumulatePromptEvent(ev, msgs, this.pending)
      })
      .with({ type: "harness" }, ({ ev }) => {
        match(ev)
          .with({ type: "worker_start" }, (w) => {
            this.workers.set(w.id, { name: w.name, title: w.title, parent_id: w.parent_id })
          })
          .with({ type: "worker_end" }, (w) => {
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
        // replaces it. The harness salvaged campaign mutations and finished
        // worker transcripts in `partial` — nothing to fold here.
        this.status = { type: "error", message }
      })
      .exhaustive()
    this.emit()
  }

  private commit(output: Dm.PromptOutput) {
    this.pending.clear()
    this.streaming.clear()
    this.transcript.push(...output.new_messages)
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

  hydrate(messages: Dm.Message[]) {
    if (this.isStreaming()) return
    this.transcript = messages
    this.emit()
  }

  view(): Dm.Message[] {
    return [...this.transcript, ...(this.streaming.get(null) ?? [])]
  }
}
