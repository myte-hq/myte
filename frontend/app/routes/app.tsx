import { twMerge } from "tailwind-merge";
import type { Route } from "./+types/app";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte prototype" },
  ];
}

export default function App() {
  return <main className="h-full grid grid-cols-[320px_1fr_320px] grid-rows-[120px_40px_1fr_120px] gap-8">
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
    <Panel className="row-span-2">
    </Panel>
    <Panel title="Decision Tree" className="row-span-2">
      <span className="text-dim">Coming soon</span>
    </Panel>
    <Panel title="Operation Log">
      <span className="text-dim">Coming soon</span>
    </Panel>
    <Panel className="flex">
      <textarea className="w-full"></textarea>
    </Panel>
    <div
      className="flex items-center justify-center"
    >
      <button
        className="px-16 py-2 bg-callout-success cursor-pointer"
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

