import { twMerge } from "tailwind-merge";
import type { Route } from "./+types/app";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte prototype" },
  ];
}

export default function App() {
  return <main className="h-full grid grid-cols-[320px_1fr_320px] grid-rows-[120px_140px_1fr_120px] gap-8">
    <Panel title="Party" className="row-span-2">
      <span className="text-dim">Coming soon</span>
    </Panel>
    <nav className="mt-6 font-serif text-center text-nowrap flex flex-col justify-center">
      <h1 className="text-6xl">Myte Prototype</h1>
      <h2 className="text-2xl">[session name] • Editing</h2>
    </nav>
    <Panel title="Dungeon Master" className="row-span-2">
      <span className="text-dim">Coming soon</span>
    </Panel>
    <Panel className="row-span-2 flex flex-col gap-4 overflow-y-scroll">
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
        That’s a solid campaign pitch. I’ll get started immediately. Give me a moment, I’ll start with the region of Far Far Away, then the starting location and our main cast.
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
    <Panel title="Decision Tree" className="row-span-2">
      <span className="text-dim">Coming soon</span>
    </Panel>
    <Panel title="Operation Log">
      <span className="text-dim">Coming soon</span>
    </Panel>
    <Panel className="flex">
      <textarea
        className="w-full resize-none"
        placeholder="Type a message"
      ></textarea>
    </Panel>
    <div
      className="flex items-center justify-center"
    >
      <button
        className="px-16 py-2 bg-success cursor-pointer"
      >
        <div className="font-bold text-xl">Send</div>
        <div className="text-sm text-dim" >Ctrl+Enter</div>
      </button>
    </div>
  </main>;
}

function Panel({
  title,
  className,
  children
}: {
  title?: string;
  className?: string;
  children?: React.ReactNode;
}) {
  return <section className={twMerge(
    "min-w-0 min-h-0 bg-panel p-4",
    className
  )}>
    {
      title
        ? <h3 className="font-medium text-l">{title}</h3>
        : null
    }
    {children}
  </section>
}

