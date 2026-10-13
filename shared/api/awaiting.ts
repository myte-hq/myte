import type { Awaiting, Reply } from "../types/dm"

/**
 * TS port of `Awaiting::accepts_text` and `Awaiting::accepts` in `myte_dm::session`.
 * The engine checks each reply again and rejects a bad one with an input error.
 */
export function acceptsText(awaiting: Awaiting): boolean {
  switch (awaiting.type) {
    case "message":
    case "follow_up":
    case "commit":
      return true
    case "choice":
      return awaiting.allow_text_input
    case "kickoff":
    case "recover":
    case "nothing":
      return false
  }
}

export function accepts(awaiting: Awaiting, reply: Reply): boolean {
  switch (reply.type) {
    case "message":
      return acceptsText(awaiting)
    case "choice":
      return (
        awaiting.type === "choice" &&
        (awaiting.multiple_choice || reply.picked.length === 1) &&
        reply.picked.every((idx) => idx < awaiting.choices.length)
      )
    case "confirm":
      return awaiting.type === "commit"
    case "continue":
      return awaiting.type === "kickoff" || awaiting.type === "recover"
  }
}
