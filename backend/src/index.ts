import { Hono } from "hono";
import { cors } from 'hono/cors'
import sql from "../db";
import { DmHarness, DmEventStream } from "@myte/engine";
import { Config } from "@myte/types/engine/Config";
import { Campaign } from "@myte/types/engine/Campaign";
import { Transcript } from "@myte/types/engine/Transcript";
import { PromptInput } from "@myte/types/engine/PromptInput";

const app = new Hono();

app.use(
  "*",
  cors({
    origin: "http://localhost:5173",
    allowHeaders: ["Content-Type"],
    allowMethods: ["GET", "POST", "PATCH", "OPTIONS"],
  }),
);

//Hono's indbyggede default screen
app.get("/", (c) => {
  return c.text("Hello Hono!");
});

//Hent alle sessions
app.get("/sessions", async (c) => {
  try {
    const sessions = await sql`
    SELECT
    id,  
    title
    FROM sessions
    ORDER BY title
    `;

    return c.json({
      ok: true,
      sessions
    })
  } catch (error) {
    console.log('Error fetching session: ', error);
    return c.json({ ok: false, error: String(error) }, 500)
  }
});

//Hent en specifik session og de characters/users som er connected
app.get("/sessions/:id", async (c) => {
  try {
    const id = c.req.param("id");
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
    LEFT JOIN campaign c on c.id = s.campaign_id
    WHERE s.id = ${id}
    `;

    return c.json({
      ok: true,
      session
    })
  } catch (error) {
    console.log('Error fetching session: ', error);
    return c.json({ ok: false, error: String(error) }, 500)
  }
})

//Hent en specifik bruger profil
app.get ("/users/:id", async (c) => {
  try {
    const id = c.req.param("id");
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
    return c.json({
        ok: true,
        user
      })
    } catch (error) {
      console.log('Error fetching session: ', error);
      return c.json({ ok: false, error: String(error) }, 500)
  }
})

//Oprettelse af en ny session
app.post('/sessions', async (c) => {
  try {
    const body = await c.req.json<{
      title?: string
      game_mode?: string
    }>()

    const title = typeof body.title === 'string' ? body.title.trim() : ''
    if (!title) {
      return c.json({ ok: false, error: 'Missing title' }, 400)
    }

    const session = await sql`
      INSERT INTO public.sessions (title, game_mode)
      VALUES (${title}, ${body.game_mode ?? "edit"})
      RETURNING *
    `
    return c.json({ ok: true, session }, 201)
  } catch (error) {
    console.error('SQL insert failed: ', error)
    return c.json({ ok: false, error: String(error) }, 500)
  }
});

//Oprettelse af nye brugere
app.post ("/users", async (c) => {
  try {
  const body = await c.req.json<{
    first_name?: string
    last_name?: string
    username?: string
    //skal have tilføjet felter når vi laver dem på databasen
  }>()

  const first_name = typeof body.first_name === 'string' ? body.first_name.trim() : ''
    if (!first_name) {
      return c.json({ ok: false, error: 'Missing first name' }, 400)
    }
  const last_name = typeof body.last_name === 'string' ? body.last_name.trim() : ''
    if (!last_name) {
      return c.json({ ok: false, error: 'Missing last name' }, 400)
    }
  
  const username = typeof body.username === 'string' ? body.username.trim() : ''
    if (!username) {
      return c.json({ ok: false, error: 'Missing username'}, 400)
    }

    const user = await sql`
      INSERT INTO users
      VALUES (${first_name}, ${last_name}, ${username})
      RETURNING *;
    `

    return c.json({ ok: true, user }, 201)
  } catch (error) {
    console.error('SQL insert failed: ', error)
    return c.json({ ok: false, error: String(error) }, 500)
  }
})

//Ændring af game_mode
app.patch("/sessions/:id/mode", async (c) => {
  try {
    const id = c.req.param("id");
    const session = await sql`
    UPDATE sessions
      SET game_mode = CASE game_mode
    WHEN 'edit' THEN 'play'
    WHEN 'play' THEN 'edit'
    END
    WHERE id = ${id}
    RETURNING *;
    `
    return c.json({ ok: true, session })
  } catch (error) {
    console.error('SQL insert failed: ', error)
    return c.json({ ok: false, error: String(error) }, 500)
  }
}) 

//Opdatering af session data. Skal nok udvides med nogle joins
app.patch("/sessions/:id", async (c) => {
  try {
    const id = c.req.param("id");
    const body = await c.req.json<{
      title?: string
      //skal have tilføjet flere felter senere
    }>()

    const title = typeof body.title === 'string' ? body.title.trim() : ''
    if (!title) {
      return c.json({ ok: false, error: 'Missing title' }, 400)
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
      return c.json({ok: false, error: "session not found"}, 404)
    }

    return c.json({ ok: true, result })
  } catch (error) {
    console.error('SQL insert failed: ', error)
    return c.json({ ok: false, error: String(error) }, 500)
  }
})

//Opdatering af  user data. Skal nok udvides med nogle joins
app.patch("/users/:id", async (c) => {
  try {
    const id = c.req.param("id");
    const body = await c.req.json<{
      first_name?: string
      last_name?: string
      username?: string
      //skal have tilføjet flere felter senere
    }>()

    const first_name =
      body.first_name !== undefined
        ? body.first_name.trim()
        : null

    const last_name =
      body.last_name !== undefined
        ? body.last_name.trim()
        : null

    const username = 
      body.username !== undefined
        ? body.username.trim()
        : null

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
      return c.json({ok: false, error: "User not found"}, 404)
    }

    return c.json({ ok: true, result })
  } catch (error) {
    console.error('SQL insert failed: ', error)
    return c.json({ ok: false, error: String(error) }, 500)
  }
})

export default app;
