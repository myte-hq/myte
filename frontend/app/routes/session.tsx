import Party from "~/components/panel/party";
import type { Route } from "./+types/session";
import OperationLog from "~/components/panel/operation-log";
import DungeonMaster from "~/components/panel/dungeon-master";
import DecisionTree from "~/components/panel/decision-tree";
import Transcript from "~/components/panel/transcript";
import PromptInput from "~/components/panel/prompt-input";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte prototype" },
  ];
}

export default function App() {
  return <main className="h-full gap-8 flex max-lg:flex-col">

    <div className="flex flex-col gap-8 w-[320px] max-lg:w-full max-lg:order-1">
      <Party />
      <DecisionTree />
      <SessionControls />
    </div>

    <div className="flex flex-col gap-8 flex-1">
      <SessionHeader />
      <Transcript />
      <PromptInput />
    </div>

    <div className="flex flex-col gap-8 w-[320px] max-lg:w-full max-lg:order-2">
      <DungeonMaster />
      <OperationLog />
      <SessionActions />
    </div>

  </main >;
}

function SessionHeader() {
  return (
    <nav className="mt-6 font-serif text-center text-nowrap flex flex-col justify-center">
      <h1 className="text-6xl">Myte Prototype</h1>
      <h2 className="text-2xl">[session name] • Editing</h2>
    </nav>
  )
}

function SessionControls() {
  return (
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
  )
}

function SessionActions() {
  return (
    <div className="flex items-center justify-center gap-4 p-8 pt-0">
      <button className="flex flex-col items-center justify-center h-12 px-16 bg-success cursor-pointer leading-none" >
        <div className="font-bold text-l">Send</div>
        <div className="text-xs text-dim" >Ctrl+Enter</div>
      </button>
    </div>
  )
}
