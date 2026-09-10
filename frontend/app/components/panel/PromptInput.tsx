import Panel from "~/components/container/Panel";

export default function PromptInput() {
  return (
    <Panel className="flex h-38">
      <textarea
        className="w-full resize-none focus:outline-none"
        placeholder="Type a message"
      ></textarea>
    </Panel>
  )
}
