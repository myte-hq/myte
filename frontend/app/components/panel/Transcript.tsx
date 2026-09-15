import Panel from "~/components/container/Panel"
import { Engine } from "@myte/shared"
import Message from "~/components/chat/Message"

/**
 * Display LLM message history as an interactive transcript (chat history).
 */
export default function Transcript({ messages, isStreaming }: { messages: Engine.Message[], isStreaming?: boolean }) {
  return (
    <Panel
      className="flex-1"
      bodyClassName="scrollbar-hidden flex flex-col gap-4"
      scrollable
      stickToBottom
    >
      {messages.map((message, idx) => (
        <Message
          key={idx}
          message={message}
          // Stream deltas only ever land in the tail message; earlier messages are done.
          isStreaming={isStreaming && idx === messages.length - 1}
        />
      ))}
    </Panel>
  )
}
