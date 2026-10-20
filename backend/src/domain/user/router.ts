import { Hono } from "hono"
import sql from "@/db"
import { Api } from "@myte/shared/"

const app = new Hono()

//Hent en specifik bruger profil
app.get("/:id", async (c) => {
  const id = c.req.param("id")
  const user = await sql`
    SELECT 
      u.first_name,
      u.last_name,
      cc.character_id,
      s.id,
      s.title
    FROM users u 
    LEFT JOIN participants p ON p.user_id = u.id
    LEFT JOIN sessions s ON s.id = p.session_id
    LEFT JOIN controlled_characters cc ON cc.participant_id = p.id
    WHERE u.id = ${id}
    `
  return c.json(Api.success({ user }))
})

//Oprettelse af nye brugere
app.post("/", async (c) => {
  const body = await c.req.json<{
    first_name?: string
    last_name?: string
    username?: string
    //skal have tilføjet felter når vi laver dem på databasen
  }>()

  const first_name = typeof body.first_name === "string" ? body.first_name.trim() : ""
  if (!first_name) {
    return c.json(Api.failure("Missing first name"), 400)
  }
  const last_name = typeof body.last_name === "string" ? body.last_name.trim() : ""
  if (!last_name) {
    return c.json(Api.failure("Missing last name"), 400)
  }

  const username = typeof body.username === "string" ? body.username.trim() : ""
  if (!username) {
    return c.json(Api.failure("Missing username"), 400)
  }

  const user = await sql`
      INSERT INTO users
      VALUES (${first_name}, ${last_name}, ${username})
      RETURNING *;
    `

  return c.json(Api.success({ user }), 201)
})

//Opdatering af  user data. Skal nok udvides med nogle joins
app.patch("/:id", async (c) => {
  const id = c.req.param("id")
  const body = await c.req.json<{
    first_name?: string
    last_name?: string
    username?: string
    //skal have tilføjet flere felter senere
  }>()

  const first_name = body.first_name !== undefined ? body.first_name.trim() : null

  const last_name = body.last_name !== undefined ? body.last_name.trim() : null

  const username = body.username !== undefined ? body.username.trim() : null

  const result = await sql`
    UPDATE users
    SET
      first_name = COALESCE(${first_name}, first_name),
      last_name = COALESCE(${last_name}, last_name),
      username = COALESCE(${username}, username),
      updated_at = now()
    WHERE id = ${id}
    RETURNING *;
    `
  if (result.length === 0) {
    return c.json(Api.failure("User not found"), 404)
  }

  return c.json(Api.success({ result }))
})

export default app
