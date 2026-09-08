import { Hono } from "hono"
import { streamSSE } from "hono/streaming"
import { cors } from 'hono/cors'
import sql from "@/db"
import { Api, Engine } from "@myte/shared/"
import { engine, typedStream } from "@/engine"
import { buildDefaultCampaign } from "@myte/engine"
import { conversation } from "@/domain/session/conversation"
import { requireAuth, type AppEnv } from "@/middleware/auth"


const app = new Hono<AppEnv>()

app.use(
  "*",
  cors({
    origin: "http://localhost:5173",
    allowHeaders: ["Content-Type", "Authorization"],
    allowMethods: ["GET", "POST", "PATCH", "OPTIONS"],
  }),
);

app.use("*", requireAuth)

//Hent alle sessions der hører til en bruger
app.get("/", async (c) => {

  const user = c.get("user")
  const userId = user.id

  const sessions = await sql`
    SELECT
      s.id,  
      s.title,
      c.campaign_color,
      c.content,
      cc.character_id
    FROM sessions s
    LEFT JOIN participants p ON p.session_id = s.id
    LEFT JOIN controlled_characters cc ON cc.participant_id = p.id
    LEFT JOIN campaigns c on c.id = s.campaign_id
    WHERE p.user_id = ${userId}
    ORDER BY c.updated_at desc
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

  const user = c.get("user")
  const userId = user.id

  const body = await c.req.json<{
    title?: string
    campaign_color?: string
  }>()

  const title = typeof body.title === "string" ? body.title.trim() : ""
  if (!title) {
    return c.json(Api.failure("Missing title"), 400)
  }

  const campaignColor = body.campaign_color?.trim() || "red";


const result = await sql.begin(async (tx) => {
  const [campaign] = await tx`
      INSERT INTO public.campaigns (campaign_color)
      VALUES (${campaignColor})
      RETURNING *
    `
  const [session] = await tx`
      INSERT INTO public.sessions (title, campaign_id)
      VALUES (
        ${title}, 
        ${campaign.id}
      )
      RETURNING *
    `
  const [participant] = await tx`
      INSERT INTO public.participants (session_id, user_id)
      VALUES (${session.id}, ${userId})
      RETURNING *
    `
  return {campaign, session, participant}
})
  return c.json(Api.success({result}), 201)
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
  return c.json(Api.success({session}))
})

//Opdatering af session data. Skal nok udvides med nogle joins
app.patch("/:id", async (c) => {
  const id = c.req.param("id")
  const body = await c.req.json<{
    title?: string
    campaign_color?: string
    //skal have tilføjet flere felter senere
  }>()

  const title = typeof body.title === "string" ? body.title.trim() : ""
  if (!title) {
    return c.json(Api.failure("Missing title"), 400)
  }

  const campaignColor = body.campaign_color?.trim() || null;

  const result = await sql.begin(async (tx) => {
    const [session] = await tx`
      UPDATE sessions
      SET
        title = COALESCE(${title}, title),
        updated_at = now()
      WHERE id = ${id}
      RETURNING *;
      `
    const [campaign] = await tx`
    UPDATE campaigns
      SET
        campaign_color = COALESCE(${campaignColor}, campaign_color),
        updated_at = now()
      WHERE id = ${session.campaign_id}
      RETURNING *;
    `
    return {campaign, session}
  })
  return c.json(Api.success({result}))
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
