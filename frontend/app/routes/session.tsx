import Party from "~/components/panel/Party"
import type { Route } from "./+types/session"
import OperationLog from "~/components/panel/OperationLog"
import DungeonMaster from "~/components/panel/DungeonMaster"
import Inventory from "~/components/panel/Inventory"
import Transcript from "~/components/panel/Transcript"
import PromptInput from "~/components/panel/PromptInput"
import SessionSelector from "~/components/panel/SessionSelector"
import ControlButton from "~/components/button/ControlButton"
import PanelContainer from "~/components/container/PanelContainer"
import testMessages from "~/utils/test-messages"
import { useLoaderData } from "react-router"
import { useState } from "react"
import { usePromptStream } from "~/hooks/usePromptStream"
import { match } from "ts-pattern"
import CharacterTitle from "~/components/panel/CharacterTitle"
import SkillsAbilities from "~/components/panel/SkillsAbilities"
import QuirksTraits from "~/components/panel/QuirksPersonality"
import Background from "~/components/panel/Background"
import ProtectedRoute from "~/components/ProtectedRoute";
import { supabase } from "~/library/supabase";

export function meta({}: Route.MetaArgs) {
  return [{ title: "Myte" }, { name: "description", content: "Myte prototype" }]
}

export async function clientLoader({ params }: Route.ClientLoaderArgs) {
  const id = params.id

  if (!id) {
    throw new Response("Missing session id", { status: 400 })
  }

  const base = import.meta.env.VITE_API_BASE || ""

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
    throw new Response("Failed to load session", { status: sessionRes.status })
  }

  if (!sessionsRes.ok) {
    throw new Response("Failed to load sessions", {
      status: sessionsRes.status,
    })
  }

  const sessionBody = await sessionRes.json()
  const sessionsBody = await sessionsRes.json()

  const rawGameMode = sessionBody.session?.[0]?.game_mode
  const gameModeLabel = rawGameMode === "edit" ? "Editing" : "Playing"

  return {
    title: sessionBody.session?.[0]?.title ?? null,
    game_mode: gameModeLabel,
    sessions: sessionsBody.sessions ?? [],
  }
}

export default function Session() {
  const { sessions } = useLoaderData<typeof clientLoader>()
  const [prompt, setPrompt] = useState("")
  const [leftOpen, setLeftOpen] = useState(true)
  const [rightOpen, setRightOpen] = useState(true)

  const {
    store,
    send: sendPrompt,
    isStreaming,
  } = usePromptStream(`${sessions.id}`)

  function send() {
    const text = prompt.trim()
    if (!text || isStreaming) return
    if (sendPrompt(text)) setPrompt("")
  }

  return (
    <ProtectedRoute>
      <main
        className="flex h-full min-h-0 min-w-0 flex-col gap-4 overflow-y-auto py-2 sm:gap-6 lg:flex-row lg:gap-4 lg:overflow-hidden"
        style={{ backgroundColor: "var(--session-background)" }}
      >
        <PanelContainer
          side="left"
          open={leftOpen}
          onToggle={() => setLeftOpen((open) => !open)}
          className="order-2 lg:order-0"
        >
          <CharacterTitle characterName="Alice" avatar="/avatar-leader.png" />
          <Inventory />
          <SkillsAbilities />
          <QuirksTraits />
          <Background />
        </PanelContainer>

        <section className="order-1 flex min-h-112 min-w-0 flex-1 flex-col gap-4 lg:order-0 lg:min-h-0">
          <div className="flex min-w-0 items-center justify-between gap-4">
            <SessionHeader />
          </div>

          <Transcript messages={store.view()} />
          <PromptInput value={prompt} onChange={setPrompt} onSend={send} isStreaming={isStreaming} />

          {match(store.status)
            .with({ type: "error" }, ({ message }) => (
            <p className="text-error font-semibold">
              {message}
            </p>
          ))
            .otherwise(() => null)}
        </section>

        <PanelContainer
          side="right"
          open={rightOpen}
          onToggle={() => setRightOpen((open) => !open)}
          className="order-3 lg:order-0"
        >
          <DungeonMaster avatar="/wizard.svg" />
          <Party />
        </PanelContainer>
      </main>
    </ProtectedRoute>
  )
}

function SessionHeader() {
  const { title, game_mode } = useLoaderData<typeof clientLoader>()
  return (
    <nav className="text-primary-foreground flex min-w-0 flex-col justify-center text-center font-serif">
      <h1 className="text-2xl sm:text-2xl lg:text-4xl">Myte Prototype</h1>
      <h2 className="text-lg sm:text-xl lg:text-1xl">
        {title ?? "[session name]"} • {game_mode ?? "Editing"}
      </h2>
    </nav>
  )
}

function SessionControls() {
  return (
    <div className="flex items-center justify-center gap-4 p-8 pt-0">
      <ControlButton>🗺️</ControlButton>
      <ControlButton>❓</ControlButton>
      <ControlButton>🐎</ControlButton>
      <ControlButton>🍸</ControlButton>
    </div>
  )
}
