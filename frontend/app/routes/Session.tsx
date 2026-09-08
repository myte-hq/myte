import Party from "~/components/panel/party";
import type { Route } from "./+types/session";
import OperationLog from "~/components/panel/operation-log";
import DungeonMaster from "~/components/panel/dungeon-master";
import DecisionTree from "~/components/panel/decision-tree";
import Transcript from "~/components/panel/transcript";
import PromptInput from "~/components/panel/prompt-input";
import ActionButton from "~/components/button/action";
import SessionSelector from "~/components/panel/session-selector";
import ControlButton from "~/components/button/control";
import { useLoaderData } from "react-router";
import ProtectedRoute from "~/components/ProtectedRoute";
import { supabase } from "~/library/supabase";

export function meta({}: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte prototype" },
  ];
}

export async function clientLoader({ params }: Route.ClientLoaderArgs) {
  const id = params.id;

  if (!id) {
    throw new Response("Missing session id", { status: 400 });
  }

  const base = import.meta.env.VITE_API_BASE || "";

  const {
    data: { session: authSession },
  } = await supabase.auth.getSession();

  if (!authSession?.access_token) {
    throw new Response("Unauthorized", { status: 401 });
  }

  const headers = {
    Authorization: `Bearer ${authSession.access_token}`,
  };

  const [sessionRes, sessionsRes] = await Promise.all([
    fetch(`${base}/sessions/${id}`, { headers }),
    fetch(`${base}/sessions`, { headers }),
  ]);

  if (!sessionRes.ok) {
    throw new Response("Failed to load session", { status: sessionRes.status });
  }

  if (!sessionsRes.ok) {
    throw new Response("Failed to load sessions", {
      status: sessionsRes.status,
    });
  }

  const sessionBody = await sessionRes.json();
  const sessionsBody = await sessionsRes.json();

const rawGameMode = sessionBody.session?.[0]?.game_mode;
const gameModeLabel =
  rawGameMode === "edit" ? "Editing" : "Playing";
  

  return {
    title: sessionBody.session?.[0]?.title ?? null,
    game_mode: gameModeLabel,
    sessions: sessionsBody.sessions ?? [],
  };
}

export default function App() {
  const { sessions } = useLoaderData<typeof clientLoader>();

  return (
    <ProtectedRoute>
      <main className="h-full gap-8 flex max-lg:flex-col p-4">
        <div className="flex flex-col gap-8 w-[320px] max-lg:w-full max-lg:order-1">
          <Party />
          <DecisionTree />
          <SessionSelector sessions={sessions} />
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
    </ProtectedRoute>
  );
}

function SessionHeader() {
  const { title, game_mode } = useLoaderData<typeof clientLoader>();
  return (
    <nav className="mt-6 font-serif text-center text-nowrap flex flex-col justify-center">
      <h1 className="text-6xl">Myte Prototype</h1>
      <h2 className="text-2xl">{title ?? "[session name]"} • {game_mode ?? "Editing"}
      </h2>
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
