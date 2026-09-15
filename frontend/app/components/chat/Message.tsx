import type { Engine } from "@myte/shared"
import { match } from "ts-pattern"
import JsonContent from "~/components/chat/JsonContent"
import MarkdownContent from "~/components/chat/MarkdownContent"

/**
 * Display a single chat history message. The rendered component(s) depends on message type.
 */
export default function Message({ message, isStreaming }: { message: Engine.Message, isStreaming?: boolean }) {
  // NOTE: This component is invisible to the user, it's just a "router" for the different kinds of messages in the chat history.
  return (
    <>
      {match(message)
        .with({ type: "system" }, (m) => <SystemMessage content={m.content} isStreaming={isStreaming} />)
        .with({ type: "user" }, (m) =>
          m.content.map((content, idx) =>
            match(content)
              .with({ type: "text" }, (m) => <UserText key={idx} content={m.text} />)
              .with({ type: "toolResult" }, (m) => <ToolResult key={idx} toolResult={m.result} />)
              .exhaustive(),
          ),
        )
        .with({ type: "assistant" }, (m) =>
          m.content.map((content, idx) => {
            // Stream deltas only ever land in the tail block; earlier blocks are done.
            const blockStreaming = isStreaming && idx === m.content.length - 1
            return match(content)
              .with({ type: "text" }, (c) => <AssistantText key={idx} content={c.text} isStreaming={blockStreaming} />)
              .with({ type: "reasoning" }, (c) => (
                <AssistantReasoning key={idx} reasoning={c.reasoning} isStreaming={blockStreaming} />
              ))
              .with({ type: "toolCall" }, (c) => (
                <AssistantToolCall key={idx} content={c.toolCall} />
              ))
              .exhaustive()
          }),
        )
        .exhaustive()}
    </>
  )
}

function SystemMessage({ content, isStreaming }: { content: string, isStreaming?: boolean }) {
  // NOTE: This component is for "system messages" - these are not used in the current prototype,
  // but they may become useful if we want to inject messages into the chat history, from the engine, e.g. "a new player has joined".
  // So they should be styled as a highlighted "system message".
  return (
    <section className="text-emphasis">
      <MarkdownContent isStreaming={isStreaming}>{content}</MarkdownContent>
    </section>
  )
}

function UserText({ content }: { content: string }) {
  // NOTE: This is an user message, its just text, users may want to use markdown, so just like assistant text, we render the content.
  return (
    <section className="wrap-break-word bg-muted p-3 sm:p-4">
      <div className="font-bold">CoolUser123</div>
      {content}
    </section>
  )
}

function ToolResult({ toolResult }: { toolResult: Engine.ToolResult }) {
  // NOTE: This is for showing the results of agent tool calls. For example: invoking workers, running campaign commands.
  // Tool call results become part of the message history because the agent needs to "see" them in the next completion request.
  // In the case of worker agent results, the text may contain markdown.
  return (
    <section className="wrap-break-word bg-muted p-3 sm:p-4">
      <div className="text-center">DM tool result</div>
      {toolResult.content.map((content, idx) => (
        <ToolResultContent key={idx} content={content} />
      ))}
    </section>
  )
}

function ToolResultContent({ content }: { content: Engine.ToolResultContent }) {
  return (
    <>
      {" "}
      {match(content)
        .with({ type: "text" }, (c) => <MarkdownContent>{c.text}</MarkdownContent>)
        .exhaustive()}
    </>
  )
}

function AssistantText({ content, isStreaming }: { content: string, isStreaming?: boolean }) {
  // NOTE: This is plain assistant text. LLMs use markdown for formatting, tables etc, so we must render content as markdown.
  return (
    <section>
      <MarkdownContent isStreaming={isStreaming}>{content}</MarkdownContent>
    </section>
  )
}

function AssistantReasoning({ reasoning, isStreaming }: { reasoning: Engine.Reasoning, isStreaming?: boolean }) {
  // NOTE: LLMs can send a variety of content types for reasoning, the most important being "text".
  // Each content block should be displayed together as part of the reasoning message.
  return (
    <section className="text-muted-foreground italic">
      {reasoning.content.map((content, idx) => (
        <ReasoningContent
          key={idx}
          content={content}
          // Reasoning deltas also land in the tail sub-block; earlier sub-blocks are done.
          isStreaming={isStreaming && idx === reasoning.content.length - 1}
        />
      ))}
    </section>
  )
}

function ReasoningContent({ content, isStreaming }: { content: Engine.ReasoningContent, isStreaming?: boolean }) {
  return (
    <>
      {match(content)
        // NOTE: Only some providers send "summary" blocks as part of their reasoning process.
        // This is very useful, for displaying brief text about what the agent is thinking about.
        .with({ type: "summary" }, (c) => <strong>{c.summary}</strong>)
        // NOTE: Reasoning text can be very long and boring to read;
        // we want an user preference that hides full reasoning, and only shows either "Thinking..." or the latest summary content block.
        .with({ type: "text" }, (c) => <MarkdownContent isStreaming={isStreaming}>{c.text}</MarkdownContent>)
        .with({ type: "encrypted" }, (_) => "<encrypted>")
        .with({ type: "redacted" }, (_) => "<redacted>")
        .exhaustive()}
    </>
  )
}

function AssistantToolCall({ content }: { content: Engine.ToolCall }) {
  return (
    <section className="wrap-break-word bg-muted p-3 sm:p-4">
      <div className="text-center">
        DM tool call: <span className="font-bold">{content.function.name}</span>
      </div>
      <JsonContent source={content.function.arguments} />
    </section>
  )
}
