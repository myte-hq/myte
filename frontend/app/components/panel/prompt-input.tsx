import Panel from "~/components/container/panel";

export default function PromptInput() {
  return (
    <Panel className="flex h-38">
      <textarea
        className="w-full resize-none"
        placeholder="Type a message"
      ></textarea>
    </Panel>
  )
}
