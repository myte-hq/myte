import { Hono } from "hono"
import { streamSSE } from "hono/streaming"
import sql from "@/db"
import { Api, Dm } from "@myte/shared"
import { harness, typedStream } from "@/harness"
import { buildDefaultCampaign } from "@myte/harness"
import { conversation } from "@/domain/session/conversation"

const app = new Hono()

//Hent alle sessions
app.get("/", async (c) => {
  const sessions = await sql`
    SELECT
    id,  
    title
    FROM sessions
    ORDER BY title
    `

  return c.json(Api.success({ sessions }))
})

//Hent en specifik session og de characters/users som er connected
app.get("/:id", async (c) => {
  const id = c.req.param("id")
  const session = await sql`
    SELECT
      s.title,
      s.game_mode,
      cc.character_id,
      c.content
    FROM sessions s
    LEFT JOIN participants p ON p.session_id = s.id
    LEFT JOIN users u ON u.id = p.user_id
    LEFT JOIN controlled_characters cc ON cc.participant_id = p.id
    LEFT JOIN campaigns c on c.id = s.campaign_id
    WHERE s.id = ${id}
    `

  return c.json(Api.success({ session }))
})

//Oprettelse af en ny session
app.post("/", async (c) => {
  const body = await c.req.json<{
    title?: string
    game_mode?: string
  }>()

  const title = typeof body.title === "string" ? body.title.trim() : ""
  if (!title) {
    return c.json(Api.failure("Missing title"), 400)
  }

  const session = await sql`
      INSERT INTO public.sessions (title, game_mode)
      VALUES (${title}, ${body.game_mode ?? "edit"})
      RETURNING *
    `
  return c.json(Api.success({ session }), 201)
})

//Ændring af game_mode
app.patch("/:id/mode", async (c) => {
  const id = c.req.param("id")
  const session = await sql`
    UPDATE sessions
      SET game_mode = CASE game_mode
    WHEN 'edit' THEN 'play'
    WHEN 'play' THEN 'edit'
    END
    WHERE id = ${id}
    RETURNING *;
    `
  return c.json(Api.success({ session }))
})

//Opdatering af session data. Skal nok udvides med nogle joins
app.patch("/:id", async (c) => {
  const id = c.req.param("id")
  const body = await c.req.json<{
    title?: string
    //skal have tilføjet flere felter senere
  }>()

  const title = typeof body.title === "string" ? body.title.trim() : ""
  if (!title) {
    return c.json(Api.failure("Missing title"), 400)
  }

  const result = await sql`
    UPDATE sessions
    SET
      title = COALESCE(${title}, title),
      updated_at = now()
    WHERE id = ${id}
    RETURNING *;
    `
  if (result.length === 0) {
    return c.json(Api.failure("session not found"), 404)
  }

  return c.json(Api.success({ result }))
})

// Getting Regions, Locations and characters + connections ids
app.get("/:id/regions", (c) =>
  c.json(Api.success({
    regions: conversation.campaign().lore.regions, 
    locations: conversation.campaign().lore.locations, 
    characters: conversation.campaign().lore.characters,
    location_map: conversation.campaign().graph.location_map,
    character_placement: conversation.campaign().graph.character_placement,
  }))
)

// Getting items data for Item Codex on interface
app.get("/:id/items", (c) => 
  c.json(Api.success({items: conversation.campaign().lore.items}))
)

// Getting House Rules data for interface
app.get("/:id/rules", (c) =>
  c.json(Api.success({rules: conversation.campaign().rules}))
)

// NOTE: Not tied to sessions yet, uses global singleton.
app.get("/:id/history", async (c) =>
  c.json(Api.success({ messages: conversation.history(), awaiting: conversation.awaiting() })),
)

const REPLY_TYPES = ["message", "choice", "confirm", "continue"]

function isReply(v: unknown): v is Dm.Reply {
  return typeof v === "object" && v !== null && REPLY_TYPES.includes((v as any).type)
}

app.post("/:id/prompt", async (c) => {
  const reply = await c.req.json<unknown>()
  if (!isReply(reply)) return c.json(Api.failure("Body is not a reply"), 400)

  // Safety guard: in case of e.g. two browser tabs on the same session,
  // block new prompts while a stream is ongoing.
  if (!conversation.begin()) return c.json(Api.failure("Prompt already streaming"), 409) // 409: Conflict

  const input: Dm.PromptInput = {
    mode: conversation.mode(),
    awaiting: conversation.awaiting(),
    reply,
    history: conversation.history(),
    campaign: conversation.campaign(),
    session: null,
  }
  try {
    const stream = await harness.streamPrompt(input)
    conversation.attach(stream)
    return streamSSE(c, async (s) => {
      const keepalive = setInterval(() => void s.writeSSE({ event: "ping", data: "" }), 5_000)

      // A closed connection cancels: no client is left to read the end of the round.
      // To stop a round and keep its work, POST /:id/interrupt.
      s.onAbort(() => stream.cancel())

      try {
        for await (const event of typedStream(stream)) {
          if (s.aborted) break // never write to a dead socket

          if (event.type === "end") {
            conversation.commit(event.output)
          }

          await s.writeSSE({
            data: JSON.stringify(event),
            event: event.type,
          })
        }
      } finally {
        clearInterval(keepalive)
        conversation.end()
      }
    })
  } catch (err) {
    // The round never started: nothing commits, and the client keeps its input.
    conversation.end()
    const message = err instanceof Error ? err.message : String(err)
    // The harness marks a reply that the stored `Awaiting` does not accept with `InvalidArg`.
    const status = (err as { code?: string }).code === "InvalidArg" ? 400 : 500
    return c.json(Api.failure(message), status)
  }
})

// The interrupted round still ends on the prompt stream, with an `end` event.
app.post("/:id/interrupt", (c) => {
  if (!conversation.interrupt()) return c.json(Api.failure("No prompt is streaming"), 409) // 409: Conflict
  return c.json(Api.success({}))
})

export default app
