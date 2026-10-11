import { match } from "ts-pattern"
import type { Dm } from ".."
import type { AssistantContent, Message, Reasoning, ToolCall, ToolResult } from "../types/dm"

/**
 * Scratch state for one in-flight streamed tool call.
 * Correlates the tool_call_begin / tool_call_delta / tool_call event triple.
 */
type PendingToolCall = {
  /** Index into the assistant message's content array. */
  contentIndex: number
  /** Raw accumulated argument text. */
  argBuffer: string
}

/**
 * Per-stream scratch state for streamed tool calls, keyed by internal call id.
 *
 * The caller owns this state. Create one per stream, pass it to every
 * accumulatePromptEvent call of that stream, and drop it (or call .clear())
 * when the stream ends.
 */
export type PendingToolState = Map<string, PendingToolCall>

/**
 * Creates the per-stream state for accumulatePromptEvent.
 */
export function createPendingToolState(): PendingToolState {
  return new Map()
}

/**
 * Helper function that appends streaming content from a PromptEvent to a chat message history.
 */
export function accumulatePromptEvent(
  event: Dm.PromptEvent,
  target: Message[],
  pending: PendingToolState,
) {
  // NOTE: like the Rust original, this runs for every event type, so an event
  // arriving when the last message is not Assistant implicitly starts a new
  // (possibly empty) assistant message.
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
      // Map has no `take`; get + delete mirrors Option::remove.
      const call = pending.get(internal_call_id)
      pending.delete(internal_call_id)
      pushToolCall(call, tool_call, content)
    })
    .with({ type: "tool_execution" }, () => {})
    .with({ type: "tool_result" }, ({ tool_result }) => pushToolResult(tool_result, target))
    .with({ type: "usage" }, () => {})
    .with({ type: "final_response" }, () => {
      // TODO: Are final responses useful while streaming?
    })
    .with({ type: "error" }, () => {
      // Informational only. A master error is terminal; the harness-level
      // "failed" event that follows tells the stream consumer to salvage.
      // Worker errors surface to their parent agent as failed tool results.
    })
    .exhaustive()
}

/**
 * Returns the content array of the last message, first appending an empty
 * assistant message if the last message is not Assistant.
 */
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
  // NOTE: Reasoning looks for a block with matching reasoning ID, otherwise creates new block.
  if (last?.type === "reasoning" && last.reasoning.id === id) {
    last.reasoning.text += delta
  } else {
    content.push({ type: "reasoning", reasoning: { id, text: delta } })
  }
}

function pushReasoningBlock(block: Reasoning, content: AssistantContent[]) {
  const last = content.at(-1)
  if (last?.type === "reasoning" && last.reasoning.id === block.id) {
    // Rust clones the block here; sharing the event payload is sufficient.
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
  // Mid-stream argument text is usually not valid JSON yet;
  // keep the raw text until it parses.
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
    // No pending tool call, we can safely assume tool streaming is unsupported.
    content.push({ type: "tool_call", tool_call: finalToolCall })
  }
}

function pushToolResult(toolResult: ToolResult, messages: Message[]) {
  messages.push({
    type: "user",
    content: [{ type: "tool_result", result: toolResult }],
  })
}
