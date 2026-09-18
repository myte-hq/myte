import Panel from "~/components/container/Panel"
import { Engine } from "@myte/shared"
import Message from "~/components/chat/Message"

/**
 * Display LLM message history as an interactive transcript (chat history).
 */
export default function Transcript({ messages }: { messages: Engine.Message[] }) {
  return (
    <Panel
      className="flex-1"
      bodyClassName="scrollbar-hidden flex flex-col gap-4"
      scrollable
      stickToBottom
    >
      {messages.map((message, idx) => (
        <Message key={idx} message={message} />
      ))}
    </Panel>
  )
}
