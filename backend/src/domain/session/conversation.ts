import { buildDefaultCampaign } from "@myte/harness"
import { Core, Dm } from "@myte/shared"

let history: Dm.Message[] = []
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
  commit(newMessages: Dm.Message[], next: Core.Campaign | null) {
    history.push(...newMessages)
    if (next) campaign = next
  },
}
