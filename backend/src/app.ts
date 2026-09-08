import { Hono } from "hono"
import { Api } from "@myte/shared"
import { cors } from "hono/cors"
import sessions from "@/domain/session/router"
import users from "@/domain/user/router"
import { HTTPException } from "hono/http-exception"

const app = new Hono()

// CORS policy: allow only requests from frontend debugging.
// TODO: Configure via .env file for prod. `origin: "*"` is fine for debug.
app.use(
  "*",
  cors({
    origin: "http://localhost:5173",
    allowHeaders: ["Content-Type", "Authorization"],
    allowMethods: ["GET", "POST", "PATCH", "OPTIONS"],
  }),
)

// Error handling stategy.
app.onError((err, c) => {
  if (err instanceof HTTPException) {
    return c.json<Api.Failure>({ ok: false, error: err.message }, err.status)
  }
  console.error(err)
  return c.json<Api.Failure>({ ok: false, error: "Internal server error" })
})

//Hono's indbyggede default screen
app.get("/", (c) => {
  return c.text("Hello Hono!")
})

app.route("/sessions", sessions)
app.route("/users", users)

export default app
