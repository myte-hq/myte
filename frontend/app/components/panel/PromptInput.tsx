import Panel from "~/components/container/Panel";

type Props = {
  value: string;
  onChange: (text: string) => void;
  onSend: () => void;
};

export default function PromptInput({ value, onChange, onSend }: Props) {
  function handleKeyDown(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    // ctrlKey || metaKey: accept Cmd on macOS, Ctrl elsewhere
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault(); // never let this become a newline
      onSend();
    }
  }

  return (
    <Panel className="flex h-38">
      <textarea
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={handleKeyDown}
        className="w-full resize-none focus:outline-none"
        placeholder="Type a message"
      ></textarea>
    </Panel>
  )
}
