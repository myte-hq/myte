import Panel from "~/components/container/panel";

export default function Transcript() {
  return (
    <Panel className="flex flex-col gap-4 flex-1 overflow-y-scroll">
      <section className="text-emphasis">
        A new session was started with an empty campaign.
      </section>
      <section className="bg-neutral p-4">
        <div className="font-bold">CoolUser123</div>
        I’d like to start a new campaign based on the Shrek universe.
        I play as Donkey and Shrek is an NPC in my party
        Our quest is to rescue Donkey’s dragon girlfriend she has been captured by evil gnomes
      </section>
      <section className="text-dim italic">
        Thinking...
      </section>
      <section>
        That’s a solid campaign pitch. I’ll get started immediately. Give me a moment, I’ll start with the region of <span className="text-emphasis">Far Far Away</span>, then the starting location and our main cast.
      </section>
      <section className="text-dim italic">
        Thinking...
      </section>
      <section className="bg-success p-4">
        <div className="font-bold">⚒️ Worldsmith</div>
        <div>Create the region "far far away"</div>
        <div className="text-right">✅ Done</div>
      </section>
      <section className="text-dim italic">
        Thinking...
      </section>
      <section className="bg-success p-4">
        <div className="font-bold">⚒️ Worldsmith</div>
        <div>Invent a good starting location</div>
        <div className="text-right">▶️ Working</div>
      </section>
    </Panel>
  )
}
