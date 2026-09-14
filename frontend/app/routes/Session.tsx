import Party from "~/components/panel/Party";
import type { Route } from "./+types/Session";
import OperationLog from "~/components/panel/OperationLog";
import DungeonMaster from "~/components/panel/DungeonMaster";
import DecisionTree from "~/components/panel/DecisionTree";
import Transcript from "~/components/panel/Transcript";
import PromptInput from "~/components/panel/PromptInput";
import ActionButton from "~/components/button/ActionButton";
import SessionSelector from "~/components/panel/SessionSelector";
import ControlButton from "~/components/button/ControlButton";
import testMessages from "~/utils/test-messages";
import { useLoaderData } from "react-router";
import { useState } from "react";
import { usePromptStream } from "~/hooks/usePromptStream";
import { match } from "ts-pattern";

export function meta({ }: Route.MetaArgs) {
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

  const [sessionRes, sessionsRes] = await Promise.all([
    fetch(`${base}/sessions/${id}`),
    fetch(`${base}/sessions`),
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

export default function Session() {
  const { sessions } = useLoaderData<typeof loader>();
  const [prompt, setPrompt] = useState("");
  const { store, send: sendPrompt, isStreaming }
    = usePromptStream("d107a096-3697-49d1-9387-a107937990fa")

  function send() {
    const text = prompt.trim();
    if (!text || isStreaming) return;
    if (sendPrompt(text)) setPrompt("")
  }

  return (
    <main className="h-full gap-8 flex max-lg:flex-col p-4">
      <div className="flex flex-col gap-8 w-[320px] max-lg:w-full max-lg:order-1">
        <Party />
        <DecisionTree />
        <SessionSelector sessions={sessions} />
      </div>

      <div className="flex flex-col gap-8 flex-1">
        <SessionHeader />
        <Transcript messages={store.view()} />
        <PromptInput value={prompt} onChange={setPrompt} onSend={send} />
        <div>
          {
            match(store.status)
              .with({ type: "error" }, ({ message }) => <>{message}</>)
              .otherwise(() => <></>)

          }
        </div>
      </div>

      <div className="flex flex-col gap-8 w-[320px] max-lg:w-full max-lg:order-2">
        <DungeonMaster />
        <OperationLog />
        <SessionActions onSend={send} isStreaming={isStreaming} />
      </div>
    </main>
  );
}

function SessionHeader() {
  const { title, game_mode } = useLoaderData<typeof loader>();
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

function SessionActions({ onSend, isStreaming }: { onSend: () => void, isStreaming: boolean }) {
  return (
    <div className="flex items-center justify-center gap-4 p-8 pt-0">
      <ActionButton disabled={isStreaming} onClick={onSend}>
        <div className="font-bold text-l">Send</div>
        <div className="text-xs text-muted-foreground">Ctrl+Enter</div>
      </ActionButton>
    </div>
  );
}
