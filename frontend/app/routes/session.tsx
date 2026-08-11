import Party from "~/components/panel/party";
import type { Route } from "./+types/session";
import OperationLog from "~/components/panel/operation-log";
import DungeonMaster from "~/components/panel/dungeon-master";
import DecisionTree from "~/components/panel/decision-tree";
import Transcript from "~/components/panel/transcript";
import PromptInput from "~/components/panel/prompt-input";
import ActionButton from "~/components/button/action";
import ControlButton from "~/components/button/control";
import { useLoaderData } from "react-router";

export function meta({}: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte prototype" },
  ];
}

export async function loader({ params }: Route.LoaderArgs) {
  const id = params.id;

  if (!id) {
    throw new Response("Missing session id", { status: 400 });
  }

  const base = import.meta.env.VITE_API_BASE || "";
  const res = await fetch(`${base}/sessions/${id}`);

  if (!res.ok) {
    throw new Response("Failed to load session", { status: res.status });
  }

  const body = await res.json();
  const title = body.session?.[0]?.title ?? null;

  return { title };
}

export default function App() {
  return (
    <main className="h-full gap-8 flex max-lg:flex-col">
      <div className="flex flex-col gap-8 w-[320px] max-lg:w-full max-lg:order-1">
        <Party />
        <DecisionTree />
        {/* <SessionControls /> */}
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
    </main>
  );
}

function SessionHeader() {
  const { title } = useLoaderData<typeof loader>();
  return (
    <nav className="mt-6 font-serif text-center text-nowrap flex flex-col justify-center">
      <h1 className="text-6xl">Myte Prototype</h1>
      <h2 className="text-2xl">{title ?? "[session name]"} • Editing</h2>
    </nav>
  );
}

function SessionControls() {
  return (
    <div className="flex items-center justify-center gap-4 p-8 pt-0">
      <ControlButton>🗺️</ControlButton>
      <ControlButton>❓</ControlButton>
      <ControlButton>🐎</ControlButton>
      <ControlButton>🍸</ControlButton>
    </div>
  );
}

function SessionActions() {
  return (
    <div className="flex items-center justify-center gap-4 p-8 pt-0">
      <ActionButton>
        <div className="font-bold text-l">Send</div>
        <div className="text-xs text-dim">Ctrl+Enter</div>
      </ActionButton>
    </div>
  );
}
