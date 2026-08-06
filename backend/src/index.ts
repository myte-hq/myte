import { Hono } from 'hono';
import sql from '../db'

const app = new Hono();
const port = process.env.PORT || 3000;

app.get('/', (c) => {
  return c.text('Hello Hono!')
})

app.get('/sessions', async (c) => {
  try {
    const title = await sql`
    SELECT
      title
    FROM sessions
    `

    return c.json({
    ok: true,
    title,
  })
  } catch (error) {
    console.log("Error fetching session title:", error);

    c.status(500)
  }
})

app.get('/sessions/:id', async (c) => {
  try {
    const id = c.req.param('id')
    const title = await sql`
    SELECT
      title
    FROM sessions
    WHERE id = ${id}
    `
    
    return c.json({
    ok: true,
    title,
  })
  } catch (error) {
    console.log("Error fetching session title:", error);

    c.status(500)
  }
})

export default app