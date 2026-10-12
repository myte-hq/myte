import { buildDefaultCampaign } from "@myte/harness"
import { Dm } from "@myte/shared"

let history: Dm.Message[] = []
let campaign = buildDefaultCampaign()
let mode: Dm.GameMode = "edit"
let awaiting: Dm.Awaiting = { type: "message" }
let streaming = false

// Conversation as a static singleton.
// One session, one turn, for the entire backend process.
// TODO: Get this shit into the database.
// - Store sessions, turns. Store history + campaign per-turn, modelled like the tui.
export const conversation = {
  history: () => history,
  campaign: () => campaign,
  mode: () => mode,
  awaiting: () => awaiting,
  begin(): boolean {
    if (streaming) return false
    streaming = true
    return true
  },
  end() {
    streaming = false
  },
  commit(output: Dm.PromptOutput) {
    history.push(...output.new_messages)
    if (output.campaign) campaign = output.campaign
    awaiting = output.next
  },
}
