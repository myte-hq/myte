import { match } from "ts-pattern"
import type { Dm } from ".."
import type {
  AssistantContent,
  Message,
  Reasoning,
  ToolCall,
  ToolResult,
  UserContent,
} from "../types/dm"

/**
 * Argument text of streamed tool calls that did not finish, by internal call id.
 * Create one per stream and clear it when the stream ends.
 */
export type PendingToolState = Map<string, string>

export function createPendingToolState(): PendingToolState {
  return new Map()
}

/**
 * Fold one PromptEvent into `target`, for live display. TS port of `TranscriptFold::feed`
 * in `myte_dm::fold`: keep the two in step. The `end` event output replaces the folded messages.
 */
export function accumulatePromptEvent(
  event: Dm.PromptEvent,
  target: Message[],
  pending: PendingToolState,
) {
  match(event)
    .with({ type: "text_delta" }, ({ text }) => pushTextDelta(text, assistantContent(target)))
    .with({ type: "reasoning_delta" }, ({ id, reasoning }) =>
      pushReasoningDelta(id, reasoning, assistantContent(target)),
    )
    .with({ type: "reasoning_block" }, ({ reasoning }) =>
      pushReasoningBlock(reasoning, assistantContent(target)),
    )
    .with({ type: "tool_call_begin" }, ({ name, internal_call_id }) => {
      // The provider id arrives with the finished call. Until then the key stands in.
      assistantContent(target).push({
        type: "tool_call",
        tool_call: { id: internal_call_id, internal_call_id, function: { name, arguments: null } },
      })
      pending.set(internal_call_id, "")
    })
    .with({ type: "tool_call_delta" }, ({ text, internal_call_id }) => {
      const buffer = pending.get(internal_call_id)
      if (buffer === undefined) return
      const next = buffer + text
      pending.set(internal_call_id, next)
      const call = findCall(target, internal_call_id)
      if (call) call.function.arguments = parseOrRaw(next)
    })
    .with({ type: "tool_call" }, ({ tool_call, internal_call_id }) => {
      pending.delete(internal_call_id)
      const call = findCall(target, internal_call_id)
      if (call) Object.assign(call, tool_call)
      else assistantContent(target).push({ type: "tool_call", tool_call })
    })
    .with({ type: "tool_result" }, ({ tool_result }) => pushToolResult(tool_result, target))
    // A master error ends the round: the "end" event that follows carries it.
    // A worker error reaches its parent agent as a failed tool result.
    .with(
      { type: "tool_execution" },
      { type: "usage" },
      { type: "final_response" },
      { type: "error" },
      () => {},
    )
    .exhaustive()
}

function assistantContent(messages: Message[]): AssistantContent[] {
  const last = messages.at(-1)
  if (last?.type === "assistant") return last.content
  const fresh: Extract<Message, { type: "assistant" }> = { type: "assistant", content: [] }
  messages.push(fresh)
  return fresh.content
}

/** Results of one turn share one user message, as in a `final_response`. */
function pushToolResult(result: ToolResult, messages: Message[]) {
  const item: UserContent = { type: "tool_result", result }
  const last = messages.at(-1)
  if (
    last?.type === "user" &&
    last.content.length > 0 &&
    last.content.every((c) => c.type === "tool_result")
  ) {
    last.content.push(item)
  } else {
    messages.push({ type: "user", content: [item] })
  }
}

function findCall(messages: Message[], internalCallId: string): ToolCall | undefined {
  for (let i = messages.length - 1; i >= 0; i--) {
    const message = messages[i]
    if (message.type !== "assistant") continue
    for (const item of message.content) {
      if (item.type === "tool_call" && item.tool_call.internal_call_id === internalCallId)
        return item.tool_call
    }
  }
  return undefined
}

function parseOrRaw(text: string): unknown {
  try {
    return JSON.parse(text)
  } catch {
    return text
  }
}

function pushTextDelta(delta: string, content: AssistantContent[]) {
  const last = content.at(-1)
  if (last?.type === "text") last.text += delta
  else content.push({ type: "text", text: delta })
}

/** A delta joins the last block when the reasoning ids match. Otherwise it opens a new block. */
function pushReasoningDelta(id: string | null, delta: string, content: AssistantContent[]) {
  const last = content.at(-1)
  if (last?.type === "reasoning" && last.reasoning.id === id) last.reasoning.text += delta
  else content.push({ type: "reasoning", reasoning: { id, text: delta } })
}

function pushReasoningBlock(block: Reasoning, content: AssistantContent[]) {
  const last = content.at(-1)
  if (last?.type === "reasoning" && last.reasoning.id === block.id) last.reasoning = block
  else content.push({ type: "reasoning", reasoning: block })
}
