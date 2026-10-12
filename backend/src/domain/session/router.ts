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

  return c.json(Api.success(sessions))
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

  return c.json(Api.success(session))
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
  return c.json(Api.success(session), 201)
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
  return c.json(Api.success(session))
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

  return c.json(Api.success(result))
})

// NOTE: Not tied to sessions yet, uses global singleton.
app.get("/:id/history", async (c) =>
  c.json(Api.success({ messages: conversation.history(), awaiting: conversation.awaiting() })),
)

const REPLY_TYPES = ["message", "choice", "confirm", "continue"]

function isReply(v: unknown): v is Dm.Reply {
  return typeof v === "object" && v !== null && REPLY_TYPES.includes((v as any).type)
}

// The body is a `Reply`. The route reads the stored `Awaiting` itself, and the engine
// checks the pair: a reply that the `Awaiting` does not accept is a 400.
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
  }
  try {
    const stream = await harness.streamPrompt(input)
    return streamSSE(c, async (s) => {
      const keepalive = setInterval(() => void s.writeSSE({ event: "ping", data: "" }), 5_000)

      s.onAbort(() => stream.cancel())

      try {
        for await (const event of typedStream(stream)) {
          if (s.aborted) break // never write to a dead socket

          if (event.type === "end") {
            conversation.commit(event.output)
          }

          if (event.type === "failed") {
            // Salvage: commit campaign mutations from commands that ran, and the
            // `Recover` in `partial.next`. The backend folds no transcript.
            conversation.commit(event.partial)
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
    // In case `streamPrompt` fails, convo will still be marked as ended.
    conversation.end()
    if (err instanceof Error && err.message.startsWith("input error")) {
      return c.json(Api.failure(err.message), 400)
    }
    throw err
  }
})

export default app
