import Panel from "~/components/container/Panel"
import ActionButton from "~/components/button/ActionButton"

type Props = {
  value: string
  onChange: (text: string) => void
  onSend: () => void
  onCancel: () => void
  isStreaming: boolean
}

export default function PromptInput({ value, onChange, onSend, onCancel, isStreaming }: Props) {
  function handleKeyDown(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    // ctrlKey || metaKey: accept Cmd on macOS, Ctrl elsewhere
    if (isStreaming) {
      if (e.key === "c" && (e.ctrlKey || e.metaKey)) {
        e.preventDefault()
        onCancel()
      }
    } else {
      if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
        e.preventDefault() // never let this become a newline
        onSend()
      }
    }
  }

  return (
    <Panel className="relative flex h-[clamp(7rem,18vh,9.5rem)] shrink-0">
      <div className="relative min-h-0 min-w-0 flex-1">
        <textarea
          value={value}
          onChange={(e) => onChange(e.target.value)}
          onKeyDown={handleKeyDown}
          className="scrollbar-hidden h-full w-full resize-none p-2 pb-14 focus:outline-none sm:p-3 sm:pb-14"
          placeholder="Type a message"
        />
        <ActionButton
          type="button"
          disabled={isStreaming}
          onClick={onSend}
          className="absolute bottom-2 right-2"
        >
          <span className="font-bold">Send</span>
          <span className="text-xs text-muted-foreground">Ctrl+Enter</span>
        </ActionButton>
      </div>
    </Panel>
  )
}
