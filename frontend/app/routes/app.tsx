import { twMerge } from "tailwind-merge";
import type { Route } from "./+types/app";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte prototype" },
  ];
}

export default function App() {
  return <main className="h-full gap-8 flex max-lg:flex-col">

    <div className="flex flex-col gap-8 w-[320px] max-lg:w-full max-lg:order-1">
      <Panel title="Party" className="min-h-64">
        <span className="text-dim">Coming soon</span>
      </Panel>
      <Panel title="Decision Tree" className="flex-1">
        <span className="text-dim">Coming soon</span>
      </Panel>
      <div className="flex items-center justify-center gap-4 p-8 pt-0">
        <button className="w-12 h-12 text-2xl bg-neutral hover:bg-emphasis cursor-pointer">
          🗺️
        </button>
        <button className="w-12 h-12 text-2xl bg-neutral hover:bg-emphasis cursor-pointer">
          ❓
        </button>
        <button className="w-12 h-12 text-2xl bg-neutral hover:bg-emphasis cursor-pointer">
          🐎
        </button>
        <button className="w-12 h-12 text-2xl bg-neutral hover:bg-emphasis cursor-pointer">
          🍸
        </button>
      </div>
    </div>

    <div className="flex flex-col gap-8 flex-1">
      <nav className="mt-6 font-serif text-center text-nowrap flex flex-col justify-center">
        <h1 className="text-6xl">Myte Prototype</h1>
        <h2 className="text-2xl">[session name] • Editing</h2>
      </nav>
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
      <Panel className="flex h-38">
        <textarea
          className="w-full resize-none"
          placeholder="Type a message"
        ></textarea>
      </Panel>
    </div>

    <div className="flex flex-col gap-8 w-[320px] max-lg:w-full max-lg:order-2">
      <Panel title="Dungeon Master" className="h-64">
        <span className="text-dim">Coming soon</span>
      </Panel>
      <Panel title="Operation Log" className="flex-1">
        <span className="text-dim">Coming soon</span>
      </Panel>
      <div className="flex items-center justify-center gap-4 p-8 pt-0">
        <button className="h-12 px-16 bg-success cursor-pointer" >
          <div className="font-bold text-l">Send</div>
          <div className="text-xs text-dim" >Ctrl+Enter</div>
        </button>
      </div>
    </div>

  </main >;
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

