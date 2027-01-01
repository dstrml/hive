import { invoke } from "@tauri-apps/api/core"
import { useCallback, useEffect, useMemo, useRef, useState } from "react"
import type { Agent } from "./workspace"

type Weekly = { percent: number; resetsAt: number | null }
type Context = { used: number; limit: number }
export type UsageEvent =
  | { kind: "weeklyUsage"; usage: Weekly }
  | ({ kind: "contextUsage" } & Context)

type Snapshot = { weekly?: Weekly; updated?: number; loading?: boolean; failed?: boolean }
const refreshInterval = 5 * 60_000
const key = (id: string) => "contextUsage:" + id

function storedContext(id: string): Context | undefined {
  try {
    const value = JSON.parse(localStorage.getItem(key(id)) || "null")
    if (Number.isFinite(value?.used) && value.used >= 0 && Number.isFinite(value.limit) && value.limit > 0) {
      return value
    }
  } catch {
    return
  }
}

export function useUsage(agent: Agent, chat: string | null, installed: boolean) {
  const [weeks, setWeeks] = useState<Partial<Record<Agent, Snapshot>>>({})
  const [contexts, setContexts] = useState<Record<string, Context>>({})
  const saved = useMemo(() => chat ? storedContext(chat) : undefined, [chat])
  const pending = useRef(new Set<Agent>())
  const canRefresh = installed && agent !== "opencode"
  const refresh = useCallback(async () => {
    if (!canRefresh || pending.current.has(agent)) return
    pending.current.add(agent)
    setWeeks((prev) => ({ ...prev, [agent]: { ...prev[agent], loading: true } }))
    let result: Snapshot
    try {
      const weekly = await invoke<Weekly | null>("weekly_usage", { agent })
      result = { weekly: weekly ?? undefined, updated: Date.now() }
    } catch {
      result = { failed: true, updated: Date.now() }
    } finally {
      pending.current.delete(agent)
    }
    setWeeks((prev) => {
      const current = prev[agent]
      if (!current?.loading) return prev
      if (result.failed && current.weekly && (current.weekly.resetsAt ?? 0) * 1000 > Date.now()) {
        return { ...prev, [agent]: { ...result, weekly: current.weekly } }
      }
      return { ...prev, [agent]: result }
    })
  }, [agent, canRefresh])

  const snapshot = weeks[agent]
  const reset = (snapshot?.weekly?.resetsAt ?? 0) * 1000
  useEffect(() => {
    if (!canRefresh || snapshot?.loading) return
    const updated = snapshot?.updated ?? 0
    const next = Math.min(updated + refreshInterval, reset > updated ? reset : Infinity)
    const check = () => {
      if (Date.now() >= next && !document.hidden) void refresh()
    }
    const timer = window.setTimeout(() => {
      if (!document.hidden) void refresh()
    }, Math.max(0, next - Date.now()))
    document.addEventListener("visibilitychange", check)
    window.addEventListener("focus", check)
    return () => {
      window.clearTimeout(timer)
      document.removeEventListener("visibilitychange", check)
      window.removeEventListener("focus", check)
    }
  }, [canRefresh, refresh, reset, snapshot])

  function record(id: string, event: UsageEvent) {
    if (event.kind === "weeklyUsage") {
      const update = { weekly: event.usage, updated: Date.now() }
      setWeeks((prev) => ({ ...prev, [agent]: update }))
    } else {
      const value = { used: event.used, limit: event.limit }
      setContexts((prev) => ({ ...prev, [id]: value }))
      localStorage.setItem(key(id), JSON.stringify(value))
    }
  }
  function forget(id: string) {
    localStorage.removeItem(key(id))
    setContexts((prev) => {
      const next = { ...prev }
      delete next[id]
      return next
    })
  }
  return {
    context: chat ? contexts[chat] ?? saved : undefined,
    weekly: installed && (!reset || reset > Date.now()) ? snapshot?.weekly : undefined,
    loading: snapshot?.loading,
    failed: snapshot?.failed,
    refresh: canRefresh ? refresh : undefined,
    record,
    forget,
  }
}
