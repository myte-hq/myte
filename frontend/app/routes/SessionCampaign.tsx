import type { Route } from "./+types/Session"
import { API_BASE } from "~/env"

export async function loader ({params}: Route.LoaderArgs) {
  const id = params.id

  if (!id) {
    throw new Response("Missing session id", { status: 400 })
  }
  const houseRules = await fetch(`${API_BASE}/sessions/${id}/rules`)

    if (!houseRules.ok) {
    throw new Response("Failed to load rules", {
      status: houseRules.status,
    })
  }

   const body = await houseRules.json()

   return {
        rules: body.rules ?? []
   }
}