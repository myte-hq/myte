import { useEffect, useState } from "react"
import type { Dm } from "@myte/shared"
import { match } from "ts-pattern"
import Panel from "~/components/container/Panel"
import ActionButton from "~/components/button/ActionButton"

type Props = {
  awaiting: Dm.Awaiting
  value: string
  onChange: (text: string) => void
  onSend: (reply: Dm.Reply) => void
  onCancel: () => void
  onInterrupt: () => void
  isStreaming: boolean
}

/**
 * The input for the current `Awaiting`. Typed text is the manual override
 * wherever the engine accepts a message reply.
 */
export default function PromptInput({ awaiting, value, onChange, onSend, onCancel, onInterrupt, isStreaming }: Props) {
  const [picked, setPicked] = useState<number[]>([])
  useEffect(() => setPicked([]), [awaiting])

  const typed = value.trim()
  const message: Dm.Reply = { type: "message", text: typed }

  const view = match(awaiting)
    .with({ type: "message" }, () => ({
      header: null,
      takesText: true,
      reply: typed ? message : null,
      label: "Send",
    }))
    .with({ type: "follow_up" }, () => ({
      header: <Notice title="Interrupted">Your next message reaches the agent with a note about the interrupt.</Notice>,
      takesText: true,
      reply: typed ? message : null,
      label: "Send",
    }))
    .with({ type: "choice" }, (choice) => ({
      header: (
        <ChoiceList
          choices={choice.choices}
          multiple={choice.multiple_choice}
          picked={picked}
          onChange={setPicked}
          disabled={isStreaming}
        />
      ),
      takesText: choice.allow_text_input,
      reply:
        choice.allow_text_input && typed
          ? message
          : choice.multiple_choice || picked.length === 1
            ? ({ type: "choice", picked } as Dm.Reply)
            : null,
      label: choice.allow_text_input && typed ? "Send" : "Pick",
    }))
    .with({ type: "commit" }, ({ action }) => ({
      header: (
        <Notice title="Proposed action">
          {action.character}: {JSON.stringify(action.action)}
        </Notice>
      ),
      takesText: true,
      reply: typed ? message : ({ type: "confirm" } as Dm.Reply),
      label: typed ? "Discuss" : "Confirm",
    }))
    .with({ type: "kickoff" }, ({ stamp }) => ({
      header: <Notice title="Kickoff">{stamp}</Notice>,
      takesText: false,
      reply: { type: "continue" } as Dm.Reply,
      label: "Start",
    }))
    .with({ type: "recover" }, ({ failure }) => ({
      header: <Notice title="The last round failed">{failure}</Notice>,
      takesText: false,
      reply: { type: "continue" } as Dm.Reply,
      label: "Retry",
    }))
    .exhaustive()

  function send() {
    if (!isStreaming && view.reply) onSend(view.reply)
  }

  function handleKeyDown(e: React.KeyboardEvent<HTMLElement>) {
    // ctrlKey || metaKey: accept Cmd on macOS, Ctrl elsewhere
    if (isStreaming) {
      if (e.key === "c" && (e.ctrlKey || e.metaKey)) {
        e.preventDefault()
        onCancel()
      } else if (e.key === "Escape") {
        e.preventDefault()
        onInterrupt()
      }
    } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault() // never let this become a newline
      send()
    }
  }

  return (
    <Panel className="relative flex shrink-0 flex-col gap-2">
      <div onKeyDown={handleKeyDown} tabIndex={-1} className="flex min-w-0 flex-col gap-2 focus:outline-none">
        {view.header}
        <div className="relative flex min-h-12 min-w-0 justify-end">
          {view.takesText ? (
            <textarea
              value={value}
              onChange={(e) => onChange(e.target.value)}
              className="scrollbar-hidden h-[clamp(5rem,14vh,7.5rem)] w-full resize-none p-2 pb-14 focus:outline-none sm:p-3 sm:pb-14"
              placeholder={awaiting.type === "message" || awaiting.type === "follow_up" ? "Type a message" : "Or type a message"}
            />
          ) : null}
          {isStreaming ? (
            <ActionButton
              type="button"
              onClick={onInterrupt}
              className={view.takesText ? "absolute bottom-2 right-2" : ""}
            >
              <span className="font-bold">Interrupt</span>
              <span className="text-xs text-muted-foreground">Esc</span>
            </ActionButton>
          ) : (
            <ActionButton
              type="button"
              disabled={!view.reply}
              onClick={send}
              className={view.takesText ? "absolute bottom-2 right-2" : ""}
            >
              <span className="font-bold">{view.label}</span>
              <span className="text-xs text-muted-foreground">Ctrl+Enter</span>
            </ActionButton>
          )}
        </div>
      </div>
    </Panel>
  )
}

function Notice({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div className="rounded-lg bg-card p-2 sm:p-3">
      <div className="text-sm font-bold text-muted-foreground">{title}</div>
      <div className="whitespace-pre-wrap">{children}</div>
    </div>
  )
}

function ChoiceList({
  choices,
  multiple,
  picked,
  onChange,
  disabled,
}: {
  choices: string[]
  multiple: boolean
  picked: number[]
  onChange: (picked: number[]) => void
  disabled: boolean
}) {
  function toggle(idx: number) {
    if (!multiple) return onChange([idx])
    onChange(picked.includes(idx) ? picked.filter((i) => i !== idx) : [...picked, idx].sort((a, b) => a - b))
  }

  return (
    <div className="flex flex-col gap-1">
      <div className="text-sm font-bold text-muted-foreground">{multiple ? "Pick any" : "Pick one"}</div>
      {choices.map((choice, idx) => (
        <label key={idx} className="flex cursor-pointer items-center gap-2 rounded-lg bg-card px-2 py-1">
          <input
            type={multiple ? "checkbox" : "radio"}
            name="choice"
            checked={picked.includes(idx)}
            disabled={disabled}
            onChange={() => toggle(idx)}
          />
          <span>{choice}</span>
        </label>
      ))}
    </div>
  )
}
