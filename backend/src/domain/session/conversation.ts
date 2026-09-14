import { buildDefaultCampaign } from "@myte/engine"
import { Engine } from "@myte/shared"

let history: Engine.Message[] = []
let campaign = buildDefaultCampaign()
let streaming = false

// Conversation as a static singleton.
// One session, one turn, for the entire backend process.
// TODO: Get this shit into the database.
// - Store sessions, turns. Store history + campaign per-turn, modelled like the tui.
export const conversation = {
  history: () => history,
  campaign: () => campaign,
  begin(): boolean {
    if (streaming) return false
    streaming = true
    return true
  },
  end() {
    streaming = false
  },
  commit(newMessages: Engine.Message[], next: Engine.Campaign | null) {
    history.push(...newMessages)
    if (next) campaign = next
  },
}
