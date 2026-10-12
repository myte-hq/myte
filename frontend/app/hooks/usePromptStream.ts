import { useCallback, useEffect, useRef, useSyncExternalStore } from "react"
import { base, interruptPrompt, runPrompt } from "~/api/promptStream"
import type { Dm } from "@myte/shared"
import { PromptStreamState } from "~/state/promptStream"

export function usePromptStream(sessionId: string) {
  const storeRef = useRef<PromptStreamState | null>(null)
  if (!storeRef.current) storeRef.current = new PromptStreamState()
  const store = storeRef.current
  const abortRef = useRef<AbortController | null>(null)
  useSyncExternalStore(store.subscribe, store.getVersion, store.getVersion)

  // Hydrate the local history state once per mount
  useEffect(() => {
    let alive = true
    fetch(`${base()}/sessions/${sessionId}/history`)
      .then((r) => (r.ok ? r.json() : null))
      .then((b) => {
        if (alive && b?.ok) store.hydrate(b.messages, b.awaiting)
      })
    return () => {
      alive = false
    }
  }, [sessionId])

  const send = useCallback(
    (reply: Dm.Reply): boolean => {
      const gen = store.begin(reply)
      if (gen === null) return false

      void (async () => {
        const ac = new AbortController()
        abortRef.current = ac
        try {
          await runPrompt({
            sessionId,
            reply,
            signal: ac.signal,
            onEvent: (ev) => store.onEvent(ev, gen),
          })
        } catch (err) {
          if (!ac.signal.aborted) store.fail(err instanceof Error ? err.message : String(err), gen)
        }
      })()
      return true
    },
    [sessionId],
  )

  const cancel = useCallback(() => {
    abortRef.current?.abort()
    store.cancel()
  }, [])

  // Keep reading the stream: the backend ends the interrupted round with an `end` event.
  const interrupt = useCallback(() => {
    if (!store.isStreaming()) return
    interruptPrompt(sessionId).catch((err) => console.warn(err))
  }, [sessionId])

  return { store, send, cancel, interrupt, isStreaming: store.isStreaming() }
}
