import type { Route } from "./+types/Session"
import { API_BASE } from "~/env"

export async function loader ({params}: Route.LoaderArgs) {
  const id = params.id

  if (!id) {
    throw new Response("Missing session id", { status: 400 })
  }
  const houseRules = await fetch(`${API_BASE}/sessions/${id}/rules`)
  const items = await fetch(`${API_BASE}/sessions/${id}/items`)

  if (!houseRules.ok) {
    throw new Response("Failed to load rules", {
      status: houseRules.status,
    })
  }
  if (!items.ok) {
    throw new Response("Failed to load items", {
      status: items.status,
    })
  }

   const houseRulesBody = await houseRules.json()
   const itemsBody = await items.json()

   /* console.log(houseRulesBody)
   console.log(itemsBody) */

   return {
        rules: houseRulesBody.rules ?? [],
        items: itemsBody.items ?? []
   }
}