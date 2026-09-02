import type { Engine } from "@myte/types";
import { match } from "ts-pattern";

/**
 * Display a single chat history message. The rendered component(s) depends on message type.
 */
export default function Message({ message }: { message: Engine.Message }) {
  return <>
    {
      match(message)
        .with({ type: "system" },
          (m) => <SystemMessage content={m.content} />)
        .with({ type: "user" },
          (m) => m.content.map((content) =>
            match(content)
              .with({ type: "text" },
                (m) => <UserText content={m.text} />)
              .with({ type: "toolResult" },
                (m) => <ToolResult content={m.result} />)
              .exhaustive()
          ))
        .with({ type: "assistant" },
          (m) => m.content.map((content) =>
            match(content)
              .with({ type: "text" },
                (m) => <AssistantText content={m.text} />)
              .with({ type: "reasoning" },
                (m) => <AssistantReasoning reasoning={m.reasoning} />)
              .with({ type: "toolCall" },
                (m) => <AssistantToolCall content={m.toolCall} />)
              .exhaustive()
          ))
        .exhaustive()
    }
  </>
}

function SystemMessage({ content }: { content: string }) {
  // TODO
  return <section className="text-emphasis">
    {content}
  </section>
}

function UserContent({ content }: { content: Engine.UserContent }) {
  return <>
    {
      match(content)
        .with({ type: "text" },
          (m) => <UserText content={m.text} />)
        .with({ type: "toolResult" },
          (m) => <ToolResult content={m.result} />)
        .exhaustive()
    }
  </>
}

function UserText({ content }: { content: string }) {
  // TODO
  return <section className="bg-neutral p-4">
    <div className="font-bold">CoolUser123</div>
    {content}
  </section>
}

function ToolResult({ content }: { content: Engine.ToolResult }) {
  // TODO
  return <section className="bg-neutral p-4">
    { /* TODO: Tool result content.. */}
  </section>
}

function AssistantText({ content }: { content: string }) {
  // TODO
  return <section>
    {content}
  </section>
}

function AssistantReasoning({ reasoning }: { reasoning: Engine.Reasoning }) {
  // TODO
  return <section className="text-dim italic">
    {
      reasoning.content.map((content, idx) => <ReasoningContent key={idx} content={content} />)
    }
  </section>
}

function ReasoningContent({ content }: { content: Engine.ReasoningContent }) {
  return <>{
    match(content)
      .with({ type: "summary" }, (c) => <strong>{c.summary}</strong>)
      .with({ type: "text" }, (c) => c.text)
      .with({ type: "encrypted" }, (_) => "<encrypted>")
      .with({ type: "redacted" }, (_) => "<redacted>")
      .exhaustive()
  }</>
}

function AssistantToolCall({ content }: { content: Engine.ToolCall }) {
  // TODO
  return <></>
}
