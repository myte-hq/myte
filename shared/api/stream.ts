import { match } from "ts-pattern"
import type { Dm } from ".."
import type { AssistantContent, Message, Reasoning, ToolCall, ToolResult } from "../types/dm"

/** A tool call between its tool_call_begin and its tool_call event. */
type PendingToolCall = {
  /** Index into the content array of the assistant message. */
  contentIndex: number
  argBuffer: string
}

/**
 * Streamed tool calls by internal call id. Create one per stream and clear it when the stream ends.
 */
export type PendingToolState = Map<string, PendingToolCall>

export function createPendingToolState(): PendingToolState {
  return new Map()
}

/**
 * Fold one PromptEvent into `target`, for live display. TS port of `TranscriptFold` in
 * `myte_dm::fold`. The `end` event output replaces the folded messages.
 */
export function accumulatePromptEvent(
  event: Dm.PromptEvent,
  target: Message[],
  pending: PendingToolState,
) {
  // NOTE: Unlike the Rust fold, every event opens an assistant message, also one with no content.
  const content = lastAssistantMessageContent(target)

  match(event)
    .with({ type: "text_delta" }, ({ text }) => pushTextDelta(text, content))
    .with({ type: "reasoning_delta" }, ({ id, reasoning }) =>
      pushReasoningDelta(id, reasoning, content),
    )
    .with({ type: "reasoning_block" }, ({ reasoning }) => pushReasoningBlock(reasoning, content))
    .with({ type: "tool_call_begin" }, ({ id, name, internal_call_id }) => {
      pushToolCallBegin(id, name, internal_call_id, content)
      pending.set(internal_call_id, {
        contentIndex: content.length - 1,
        argBuffer: "",
      })
    })
    .with({ type: "tool_call_delta" }, ({ text, internal_call_id }) => {
      const call = pending.get(internal_call_id)
      if (call) updatePendingToolCall(text, call, content)
    })
    .with({ type: "tool_call" }, ({ tool_call, internal_call_id }) => {
      const call = pending.get(internal_call_id)
      pending.delete(internal_call_id)
      pushToolCall(call, tool_call, content)
    })
    .with({ type: "tool_execution" }, () => {})
    .with({ type: "tool_result" }, ({ tool_result }) => pushToolResult(tool_result, target))
    .with({ type: "usage" }, () => {})
    .with({ type: "final_response" }, () => {})
    // A master error ends the round: the "end" event that follows carries it.
    // A worker error reaches its parent agent as a failed tool result.
    .with({ type: "error" }, () => {})
    .exhaustive()
}

function lastAssistantMessageContent(messages: Message[]): AssistantContent[] {
  const last = messages.at(-1)
  if (last?.type === "assistant") return last.content
  const fresh: Extract<Message, { type: "assistant" }> = {
    type: "assistant",
    content: [],
  }
  messages.push(fresh)
  return fresh.content
}

function pushTextDelta(delta: string, content: AssistantContent[]) {
  const last = content.at(-1)
  if (last?.type === "text") last.text += delta
  else content.push({ type: "text", text: delta })
}

function pushReasoningDelta(id: string | null, delta: string, content: AssistantContent[]) {
  const last = content.at(-1)
  if (last?.type === "reasoning" && last.reasoning.id === id) {
    last.reasoning.text += delta
  } else {
    content.push({ type: "reasoning", reasoning: { id, text: delta } })
  }
}

function pushReasoningBlock(block: Reasoning, content: AssistantContent[]) {
  const last = content.at(-1)
  if (last?.type === "reasoning" && last.reasoning.id === block.id) {
    last.reasoning = block
  } else {
    content.push({ type: "reasoning", reasoning: block })
  }
}

function pushToolCallBegin(
  id: string,
  name: string,
  internal_call_id: string,
  content: AssistantContent[],
) {
  content.push({
    type: "tool_call",
    tool_call: {
      id,
      internal_call_id,
      function: { name, arguments: null },
    },
  })
}

function updatePendingToolCall(
  text: string,
  pending: PendingToolCall,
  content: AssistantContent[],
) {
  pending.argBuffer += text
  const item = content[pending.contentIndex]
  if (item?.type !== "tool_call") return
  // Mid-stream argument text is usually not valid JSON yet: keep the raw text until it parses.
  try {
    item.tool_call.function.arguments = JSON.parse(pending.argBuffer)
  } catch {
    item.tool_call.function.arguments = pending.argBuffer
  }
}

function pushToolCall(
  pendingCall: PendingToolCall | undefined,
  finalToolCall: ToolCall,
  content: AssistantContent[],
) {
  if (pendingCall) {
    const item = content[pendingCall.contentIndex]
    if (item?.type === "tool_call") item.tool_call = finalToolCall
  } else {
    // No tool_call_begin: the provider did not stream this call.
    content.push({ type: "tool_call", tool_call: finalToolCall })
  }
}

function pushToolResult(toolResult: ToolResult, messages: Message[]) {
  messages.push({
    type: "user",
    content: [{ type: "tool_result", result: toolResult }],
  })
}
