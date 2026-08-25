import { Hono } from "hono"
import sql from "@/db"
import { Api } from "@myte/types/"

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
app.post("/sessions", async (c) => {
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
app.patch("/sessions/:id/mode", async (c) => {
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
app.patch("/sessions/:id", async (c) => {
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

export default app
