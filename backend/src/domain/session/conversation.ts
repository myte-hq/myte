import { buildDefaultCampaign, kickoffContext, type MyteStream } from "@myte/harness"
import { Dm } from "@myte/shared"

let history: Dm.Message[] = []
let campaign = buildDefaultCampaign()
let mode: Dm.GameMode = "edit"
let awaiting: Dm.Awaiting = { type: "message" }
let streaming = false
let active: MyteStream | null = null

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
  /** Keep the stream of the round in flight, so that a request can interrupt it. */
  attach(stream: MyteStream) {
    active = stream
  },
  /** Interrupt the round in flight. False when no round streams. */
  interrupt(): boolean {
    if (!active) return false
    active.interrupt()
    return true
  },
  end() {
    streaming = false
    active = null
  },
  commit(output: Dm.PromptOutput) {
    // A checkpoint op closes the checkpoint and opens the child right away: the child
    // has an empty chat and awaits a kickoff with the context of the closed chat and
    // the message of the op. The round's campaign moves over. No tree here, so the stamp is dropped.
    const op = output.end.type === "completed" ? output.end.op : null
    if (op?.type === "checkpoint") {
      const context = kickoffContext([...history, ...output.new_messages])
      history = []
      if (output.campaign) campaign = output.campaign
      if (op.game_mode) mode = op.game_mode
      awaiting = {
        type: "kickoff",
        context,
        message: op.message,
        author: { type: "persona", name: op.author },
        allow_custom_message: op.allow_custom_message,
      }
      return
    }
    history.push(...output.new_messages)
    if (output.campaign) campaign = output.campaign
    awaiting = output.next
  },
}
