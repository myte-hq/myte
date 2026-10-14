import { Api, type Dm } from "@myte/shared"
import { match } from "ts-pattern"

export type StreamStatus =
  | { type: "ready" }
  | { type: "working" }
  | { type: "thinking" }
  | { type: "typing" }
  | { type: "calling" }
  | { type: "waiting" }
  | { type: "error"; message: string }

/**
 * Port of `status_from_event` in the TUI. `null` keeps the status. A master `error`
 * event keeps it too: the round goes on until its `end` event.
 */
function statusFromEvent(ev: Dm.PromptEvent): StreamStatus | null {
  return match(ev)
    .returnType<StreamStatus | null>()
    .with({ type: "text_delta" }, () => ({ type: "typing" }))
    .with({ type: "reasoning_delta" }, { type: "reasoning_block" }, () => ({ type: "thinking" }))
    .with({ type: "tool_call_begin" }, { type: "tool_call_delta" }, () => ({ type: "calling" }))
    .with({ type: "tool_call" }, { type: "tool_execution" }, () => ({ type: "working" }))
    .with({ type: "tool_result" }, () => ({ type: "waiting" }))
    .otherwise(() => null)
}

export type WorkerInfo = {
  name: string
  title: string
  parent_id: Dm.WorkerId | null
}

export class PromptStreamState {
  transcript: Dm.Message[] = []
  /** What the next round accepts. The backend stores it; each round end replaces it. */
  awaiting: Dm.Awaiting = { type: "message" }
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
      .with({ type: "calling" }, () => "Calling...")
      .with({ type: "waiting" }, () => "Waiting...")
      .with({ type: "error" }, () => "Error")
      .exhaustive()

  readonly activeWorkerCount = () => this.workers.size

  isStreaming() {
    return this.status.type !== "ready" && this.status.type !== "error"
  }

  begin(reply: Dm.Reply): number | null {
    if (this.isStreaming()) return null
    if (reply.type === "message" && !reply.text.trim()) return null
    const gen = ++this.generation

    this.pending.clear()
    this.streaming.clear()
    // Local echo of a typed message - replaced with the backend's authoritative copy on end.
    // Other replies get no echo: the engine writes their input text.
    this.streaming.set(
      null,
      reply.type === "message" ? [{ type: "user", content: [{ type: "text", text: reply.text }] }] : [],
    )
    this.status = { type: "working" }
    this.emit()

    return gen
  }

  onEvent(event: Dm.StreamEvent, gen: number) {
    if (gen !== this.generation || !this.isStreaming()) return
    match(event)
      .with({ type: "prompt" }, ({ ev, worker_id }) => {
        const status = worker_id === null ? statusFromEvent(ev) : null
        if (status) this.status = status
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
          .with({ type: "agent_context" }, () => {})
          .exhaustive()
      })
      // A failed round ends here too. Its `next` is a `Recover`, which shows the failure.
      .with({ type: "end" }, ({ output }) => this.commit(output))
      .exhaustive()
    this.emit()
  }

  private commit(output: Dm.PromptOutput) {
    this.pending.clear()
    this.streaming.clear()
    this.transcript.push(...output.new_messages)
    this.awaiting = output.next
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

  hydrate(messages: Dm.Message[], awaiting: Dm.Awaiting) {
    if (this.isStreaming()) return
    this.transcript = messages
    this.awaiting = awaiting
    this.emit()
  }

  view(): Dm.Message[] {
    return [...this.transcript, ...(this.streaming.get(null) ?? [])]
  }
}
