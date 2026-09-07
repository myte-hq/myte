import { Hono } from "hono"
import { streamSSE } from "hono/streaming"
import { cors } from 'hono/cors'
import sql from "@/db"
import { Api, Engine } from "@myte/shared/"
import { engine, typedStream } from "@/engine"
import { buildDefaultCampaign } from "@myte/engine"
import { conversation } from "@/domain/session/conversation"

const app = new Hono()

app.use(
  "*",
  cors({
    origin: "http://localhost:5173",
    allowHeaders: ["Content-Type"],
    allowMethods: ["GET", "POST", "PATCH", "OPTIONS"],
  }),
);

//Hent alle sessions
app.get("/", async (c) => {
  const sessions = await sql`
    SELECT
    id,  
    title
    FROM sessions
    ORDER BY title
    `

  return c.json(Api.success({sessions}))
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

  return c.json(Api.success({session}))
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
app.get("/:id/history", async (c) => c.json(Api.success({ messages: conversation.history() })))

app.post("/:id/prompt", async (c) => {
  const body = await c.req.json<{ message?: string }>()
  const message = body.message?.trim()
  if (!message) return c.json(Api.failure("Missing message"), 400)

  // Safety guard: in case of e.g. two browser tabs on the same session,
  // block new prompts while a stream is ongoing.
  if (!conversation.begin()) return c.json(Api.failure("Prompt already streaming"), 409) // 409: Conflict

  const mode: Engine.PromptMode = {
    type: "edit",
    message,
  }
  try {
    const stream = await engine.streamPrompt(mode, conversation.history(), conversation.campaign())
    return streamSSE(c, async (s) => {
      const keepalive = setInterval(() => void s.writeSSE({ event: "ping", data: "" }), 5_000)

      // TODO: The engine stream should be dropped on abort to save compute.
      // Current simplistic abort behaviour:
      // convo marked as ended, stream is ignored, but will carry on to completion in the background...
      s.onAbort(() => {
        conversation.end()
        clearInterval(keepalive)
      })

      for await (const event of typedStream(stream)) {
        if (event.type === "end") {
          conversation.commit(event.output.newMessages, event.output.campaign)
        }

        await s.writeSSE({
          data: JSON.stringify(event),
          event: event.type,
        })
      }

      clearInterval(keepalive)
    })
  } catch (err) {
    throw err
  } finally {
    // Ensure the conversation is marked as ended, always
    conversation.end()
  }
})

export default app
