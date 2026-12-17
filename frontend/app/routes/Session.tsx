import Party from "~/components/panel/Party"
import type { Route } from "./+types/Session"
import OperationLog from "~/components/panel/OperationLog"
import DungeonMaster from "~/components/panel/DungeonMaster"
import Inventory from "~/components/panel/Inventory"
import Transcript from "~/components/panel/Transcript"
import PromptInput from "~/components/panel/PromptInput"
import SessionSelector from "~/components/panel/SessionSelector"
import ControlButton from "~/components/button/ControlButton"
import PanelContainer from "~/components/container/PanelContainer"
import testMessages from "~/utils/test-messages"
import { useLoaderData, useFetcher } from "react-router"
import { API_BASE } from "~/env"
import { useState, useEffect, useRef } from "react"
import { usePromptStream } from "~/hooks/usePromptStream"
import { match } from "ts-pattern"
import type { Dm } from "@myte/shared"
import CharacterTitle from "~/components/panel/CharacterTitle"
import SkillsAbilities from "~/components/panel/SkillsAbilities"
import QuirksTraits from "~/components/panel/QuirksPersonality"
import Background from "~/components/panel/Background"
import Regions from "~/components/panel/Regions"
import Codex from "~/components/panel/Codex"
import Rules from "~/components/panel/Rules"

export function meta({ }: Route.MetaArgs) {
  return [{ title: "Myte" }, { name: "description", content: "Myte prototype" }]
}

export async function loader({ params }: Route.LoaderArgs) {
  const id = params.id

  if (!id) {
    throw new Response("Missing session id", { status: 400 })
  }

  const [sessionRes, sessionsRes] = await Promise.all([
    fetch(`${API_BASE}/sessions/${id}`),
    fetch(`${API_BASE}/sessions`),
    
  ])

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
  const gameModeLabels: Record<string, string> = {
    edit: "Editing",
    play: "Playing",
    debug: "In Surgery",
  }
  const gameModeLabel = gameModeLabels[rawGameMode] ?? "Playing"

  return {
    id,
    title: sessionBody.session?.[0]?.title ?? null,
    game_mode: gameModeLabel,
    sessions: sessionsBody.sessions ?? [],
  }
}

export default function Session() {
  const { sessions, id } = useLoaderData<typeof loader>()
  const [prompt, setPrompt] = useState("")
  const [dmAvatar, setDmAvatar] = useState("/dm/Idle.svg")
  const [leftOpen, setLeftOpen] = useState(true)
  const [rightOpen, setRightOpen] = useState(true)
  const indexFetcher = useFetcher()
  const streamed = useRef(false)
  const fetcherUrl = `/sessions/${id}/world-index`

  useEffect(() => {
    indexFetcher.load(fetcherUrl)
  }, [id])

  useEffect (() => {
    if(store.status.type === "error") {
      setDmAvatar("/dm/Error.svg")
    } else if (store.status.type === "waiting") {
      setDmAvatar("/dm/Waiting.svg")
    } else if (store.status.type === "calling") {
      setDmAvatar("/dm/Calling.svg")
    } else if (store.status.type === "typing") {
      setDmAvatar("/dm/Typing.svg")
    } else if(store.status.type === "thinking") {
      setDmAvatar("/dm/Thinking.svg")
    } else if(store.status.type === "working") {
      setDmAvatar("/dm/Working.svg")
    } else {
      setDmAvatar("/dm/Idle.svg")
    }
  })

  const {
    store,
    send: sendPrompt,
    cancel: cancelPrompt,
    interrupt,
    isStreaming,
  } = usePromptStream("d107a096-3697-49d1-9387-a107937990fa")

  function send(reply: Dm.Reply) {
    if (isStreaming) return
    if (sendPrompt(reply)) setPrompt("")
  }

  function cancel() {
    cancelPrompt()
  }

    useEffect(() => {
    if (isStreaming) {
      streamed.current = true
    } else if (streamed.current) {
      streamed.current = false
      indexFetcher.load(fetcherUrl)
    }
  }, [isStreaming, id])

  return (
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

        <Transcript messages={store.view()} isStreaming={isStreaming} />
        <PromptInput
          awaiting={store.awaiting}
          value={prompt}
          onChange={setPrompt}
          onSend={send}
          onCancel={cancel}
          onInterrupt={interrupt}
          isStreaming={isStreaming}
        />

        {match(store.status)
          .with({ type: "error" }, ({ message }) => <>{message}</>)
          .otherwise(() => null)}
      </section>

      <PanelContainer
        side="right"
        open={rightOpen}
        onToggle={() => setRightOpen((open) => !open)}
        className="order-3 lg:order-0"
      >
        <DungeonMaster
          avatar={dmAvatar}
          status={store.statusText()}
          activeWorkerCount={store.activeWorkerCount()}
        />
        <Party />
        <h2 className="text-4xl font-serif"> World index </h2>
        {indexFetcher.data && (
            <Regions
                regions={indexFetcher.data.regions ?? []}
                locations={indexFetcher.data.locations ?? []}
                characters={indexFetcher.data.characters ?? []}
                location_map={indexFetcher.data.location_map}
                character_placement={indexFetcher.data.character_placement}
            />
        )}
        <Codex items={indexFetcher.data?.items ?? []}/>
        <Rules houseRules={indexFetcher.data?.rules ?? []}/>
      </PanelContainer>
    </main>
  )
}

function SessionHeader() {
  const { title, game_mode } = useLoaderData<typeof loader>()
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
