import { Hono } from "hono";
import sql from "../db";
import { DmHarness, DmEventStream } from "@myte/engine";
import { Config } from "@myte/types/engine/Config";
import { Campaign } from "@myte/types/engine/Campaign";
import { Transcript } from "@myte/types/engine/Transcript";
import { PromptInput } from "@myte/types/engine/PromptInput";

const app = new Hono();

//Hono's indbyggede default screen
app.get("/", (c) => {
  return c.text("Hello Hono!");
});

//En lille select all sessions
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

//Find en specifik session og de characters/users som er connected
app.get("/sessions/:id", async (c) => {
  try {
    const id = c.req.param("id");
    const session = await sql`
    SELECT
      s.title,
      s.game_mode,
      cc.character_id
    FROM sessions s
    LEFT JOIN participants p ON p.session_id = s.id
    LEFT JOIN users u ON u.id = p.user_id
    LEFT JOIN controlled_characters cc ON cc.participant_id = p.id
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

//End point for at oprette en ny session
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

export default app;
