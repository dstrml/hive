import { getVersion } from "@tauri-apps/api/app"
import { Channel, invoke, isTauri } from "@tauri-apps/api/core"
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react"

export function useUpdater(hasWork: boolean, error: (reason: unknown) => void) {
  const [version, setVersion] = useState("")
  const [busy, setBusy] = useState(false)
  const [status, setStatus] = useState("")
  const [installed, setInstalled] = useState("")
  const pending = useRef(hasWork)
  useLayoutEffect(() => {
    pending.current = hasWork
  }, [hasWork])

  const restart = useCallback(() => {
    if (pending.current) {
      error("Finish running chats and send or clear your drafts before restarting.")
      return
    }
    invoke("restart_after_update").catch(error)
  }, [error])

  const check = useCallback(async (manual: boolean) => {
    setBusy(true)
    setStatus("")
    const progress = new Channel<string>()
    progress.onmessage = setStatus
    try {
      const next = await invoke<string | null>("check_for_updates", { manual, progress })
      if (next) {
        setInstalled(next)
        if (!pending.current) restart()
      }
    } catch (e) {
      setStatus("")
      error(e)
    } finally {
      setBusy(false)
    }
  }, [error, restart])

  useEffect(() => {
    if (!isTauri()) return
    getVersion().then(setVersion).catch(error)
    if (import.meta.env.PROD) void check(false)
  }, [check, error])

  return { version, busy, status, installed, check: () => check(true), restart }
}
