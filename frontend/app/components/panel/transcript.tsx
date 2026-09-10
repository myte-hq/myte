import Panel from "~/components/container/panel";
import { Engine } from "@myte/shared";
import Message from "~/components/chat/Message";

/**
 * Display LLM message history as an interactive transcript (chat history).
 */
export default function Transcript({ messages }: { messages: Engine.Message[] }) {
  return (
    <Panel className="flex flex-col gap-4 flex-1 overflow-y-scroll">
      {messages.map((message, idx) => <Message key={idx} message={message} />)}
    </Panel>
  )
}
