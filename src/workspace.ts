import { Channel, invoke, isTauri } from "@tauri-apps/api/core"
import { getCurrentWebview } from "@tauri-apps/api/webview"
import type { EditorView } from "@codemirror/view"
import { useCallback, useEffect, useRef, useState } from "react"
import { useUpdater } from "./updater"
import { useUsage, type UsageEvent } from "./usage"
import { trimPrompt, type Badge } from "./badges"
import { applyBlockEvent, type Block, type BlockEvent } from "./blocks"
import { editDraft, emptyDraft, type Draft } from "./edits"
import codex from "@lobehub/icons-static-svg/icons/codex-color.svg"
import claude from "@lobehub/icons-static-svg/icons/claude-color.svg"
import antigravity from "@lobehub/icons-static-svg/icons/antigravity-color.svg"
import opencode from "@lobehub/icons-static-svg/icons/opencode.svg"

export const agents = {
  codex: { name: "Codex", icon: codex, binary: "codex" },
  antigravity: { name: "Antigravity", icon: antigravity, binary: "agy" },
  opencode: { name: "OpenCode", icon: opencode, binary: "opencode" },
  claude: { name: "Claude", icon: claude, binary: "claude" },
}
export type Agent = keyof typeof agents
export const agentIds = Object.keys(agents) as Agent[]
export const desktop = isTauri()
export const fileName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) || path
export type Chat = {
  id: string
  agent: Agent
  title: string
  project: string | null
  pinned: boolean
  updated: number
  external: boolean
  hit?: { turn: string; preview: string }
}
export type Library = { chats: Chat[]; projects: string[] }
export type Turn = {
  id: string
  replaces: string | null
  prompt: string
  badges: Badge[]
  files: string[]
  blocks: Block[]
  stopped: boolean
  error: string | null
}
export type Approval = {
  kind: "approval"
  id: string
  title: string
  detail: string
  options: string[]
  question: boolean
}
type AgentEvent = BlockEvent | Approval | UsageEvent | { kind: "ready" }
export type Running = {
  id: string
  startedAt: number
  starting: boolean
  approval?: Approval
  stopping?: boolean
}
type Page = { id: string | null; project: string | null; agent: Agent }
export type Panel =
  | { type: "settings" | "search" }
  | { type: "rename" | "delete"; chat: Chat }
  | { type: "remove"; path: string }
export type Permission = "default" | "plan" | "acceptEdits" | "auto" | "dontAsk" | "bypassPermissions"
type AgentOptions = {
  model: string
  modelName?: string
  effort: string
  permission?: Exclude<Permission, "bypassPermissions">
  plan?: boolean
}
export type Theme = "system" | "light" | "dark"
const emptyOptions: AgentOptions = { model: "", effort: "" }
const initialAgent = (localStorage.getItem("agent") || "codex") as Agent

function useStored<T>(key: string, initial: T) {
  const [value, set] = useState<T>(() => JSON.parse(localStorage.getItem(key) || "null") ?? initial)
  useEffect(() => {
    localStorage.setItem(key, JSON.stringify(value))
  }, [key, value])
  return [value, set] as const
}

export function useWorkspace() {
  const [library, setLibrary] = useState<Library>({ projects: [], chats: [] })
  const [paths, setPaths] = useState<Partial<Record<Agent, string | null>>>({})
  const [panel, setPanel] = useState<Panel | null>(null)
  const [find, setFind] = useState<{ query: string; turn?: string } | null>(null)
  const findInput = useRef<HTMLInputElement>(null)
  const [toast, setToast] = useState("")
  const [timeline, setTimeline] = useState<{ pages: Page[]; index: number }>({
    pages: [{ id: null, project: null, agent: initialAgent }],
    index: 0,
  })
  const [theme, setTheme] = useStored<Theme>("theme", "system")
  const [sidebar, setSidebar] = useStored("sidebar", true)
  const [options, setOptions] = useStored<Partial<Record<Agent, AgentOptions>>>("options", {})
  const [systemPrompts, setSystemPrompts] = useStored<Partial<Record<Agent, string>>>("systemPrompts", {})
  const [bypassPage, setBypassPage] = useState<Page | null>(null)
  const [drafts, setDrafts] = useState<Record<string, Draft>>({})
  const [threads, setThreads] = useState<Record<string, Turn[]>>({})
  const [historyFailure, setHistoryFailure] = useState<{ chat: string; message: string } | null>(null)
  const [historyAttempt, retry] = useState(0)
  const [scans, setScans] = useState<Record<string, { pending: boolean; failures: string[] }>>({})
  const scanRefresh = useRef<number | null>(null)
  const [runs, setRuns] = useState<Record<string, Running>>({})
  const [forking, setForking] = useState<string | null>(null)
  const [git, setGit] = useState<{ project: string; branch: string } | null>(null)
  const [unread, setUnread] = useState<Set<string>>(new Set())
  const page = timeline.pages[timeline.index]
  const { id, agent, project } = page
  const usage = useUsage(agent, id, desktop && !!paths[agent])
  const branch = git?.project === project ? git.branch : null
  const chat = library.chats.find((c) => c.id === id)
  const draftKey = id ?? "new"
  const draft = drafts[draftKey] ?? emptyDraft
  const running = id ? runs[id] : undefined
  const turns = id ? threads[id] : []
  const lastTurn = turns?.at(-1)
  const editableTurn =
    running && !running.starting && !running.stopping && !draft.edit && running.id === lastTurn?.id
      ? lastTurn
      : undefined
  const loaded = !!turns
  const config = options[agent] ?? emptyOptions
  const permission: Permission = page === bypassPage
    ? "bypassPermissions"
    : config.permission ?? (config.plan ? "plan" : "default")
  const input = useRef<EditorView | null>(null)
  const active = useRef(new Set<string>())
  const current = useRef(id)
  const libraryTicket = useRef(0)
  const error = useCallback((reason: unknown) => setToast(String(reason)), [])
  const updater = useUpdater(
    !!forking || Object.keys(runs).length > 0 || Object.values(drafts).some((d) => d.edit || d.text.length || d.files.length),
    error,
  )
  const focus = useCallback(() => requestAnimationFrame(() => {
    if (findInput.current) findInput.current.focus()
    else input.current?.focus()
  }), [])

  function openFind() {
    if (findInput.current) findInput.current.focus()
    else if (id) setFind({ query: "" })
  }
  function closeFind() {
    setFind(null)
    focus()
  }

  const refresh = useCallback(async () => {
    const ticket = ++libraryTicket.current
    const data = await invoke<Library>("library", { query: "" })
    if (ticket === libraryTicket.current) setLibrary(data)
  }, [])
  const detect = useCallback(async () => {
    if (!desktop) return
    const found = await invoke<typeof paths>("installed")
    setPaths(found)
    return found
  }, [])
  async function scanNewProject(project: string) {
    setScans((old) => ({ ...old, [project]: { pending: true, failures: [] } }))
    try {
      const available = Object.keys(paths).length ? paths : await detect()
      const installed = agentIds.filter((agent) => available?.[agent])
      const results = await Promise.allSettled(
        installed.map(async (agent) => {
          await invoke("discover_sessions", { project, agent })
          if (scanRefresh.current === null) {
            scanRefresh.current = window.setTimeout(() => {
              scanRefresh.current = null
              refresh().catch(error)
            }, 150)
          }
        }),
      )
      const failures = results.flatMap((r, i) =>
        r.status === "rejected" ? [agents[installed[i]].name + " · " + String(r.reason)] : [],
      )
      if (scanRefresh.current !== null) {
        window.clearTimeout(scanRefresh.current)
        scanRefresh.current = null
        await refresh()
      }
      setScans((old) => ({ ...old, [project]: { pending: false, failures } }))
    } catch (reason) {
      setScans((old) => ({ ...old, [project]: { pending: false, failures: [String(reason)] } }))
      error(reason)
    }
  }

  useEffect(() => {
    if (!desktop) return
    refresh().catch(error)
    detect()
      .then((found) => {
        const available = agentIds.find((a) => found?.[a])
        if (available && !found?.[initialAgent]) {
          setTimeline((t) =>
            t.pages.length === 1 ? { pages: [{ ...t.pages[0], agent: available }], index: 0 } : t,
          )
        }
      })
      .catch(error)
  }, [refresh, detect, error])
  useEffect(() => {
    const media = matchMedia("(prefers-color-scheme: dark)")
    const apply = () => {
      document.documentElement.dataset.theme = theme === "system" ? (media.matches ? "dark" : "light") : theme
    }
    apply()
    media.addEventListener("change", apply)
    return () => media.removeEventListener("change", apply)
  }, [theme])
  useEffect(() => {
    if (!toast) return
    const timer = setTimeout(() => setToast(""), 4600)
    return () => clearTimeout(timer)
  }, [toast])
  useEffect(() => {
    current.current = id
    if (id) {
      setUnread((old) => {
        const next = new Set(old)
        next.delete(id)
        return next
      })
    }
    focus()
  }, [id, focus])
  useEffect(() => {
    if (!id || loaded) return
    let live = true
    setHistoryFailure(null)
    invoke<Turn[]>("history", { chat: id })
      .then((data) => {
        if (live) setThreads((old) => ({ ...old, [id]: data }))
        if (chat?.external) refresh().catch(error)
      })
      .catch((reason) => {
        if (live) setHistoryFailure({ chat: id, message: String(reason) })
      })
    return () => {
      live = false
    }
  }, [id, loaded, chat?.external, historyAttempt, error, refresh])
  useEffect(() => {
    if (!desktop || !project) return
    let live = true
    let pending = false
    let timer: number | undefined
    const refreshBranch = async () => {
      if (pending) return
      window.clearTimeout(timer)
      pending = true
      const name = await invoke<string | null>("branch", { project }).catch(() => null)
      pending = false
      if (!live) return
      setGit((current) => {
        if (!name) return null
        if (current?.project === project && current.branch === name) return current
        return { project, branch: name }
      })
      if (name && document.hasFocus()) timer = window.setTimeout(refreshBranch, 5000)
    }
    refreshBranch()
    window.addEventListener("focus", refreshBranch)
    return () => {
      live = false
      window.removeEventListener("focus", refreshBranch)
      window.clearTimeout(timer)
    }
  }, [project, running?.id])

  function setDraft(patch: Partial<Draft>) {
    setDrafts((prev) => ({ ...prev, [draftKey]: { ...emptyDraft, ...prev[draftKey], ...patch } }))
  }
  function editLast() {
    if (!editableTurn || !id || !active.current.has(id)) return
    stop()
    setDraft(editDraft(editableTurn, draft))
    focus()
  }
  function cancelEdit() {
    if (!draft.edit) return
    setDraft({ ...draft.edit.previous, edit: undefined })
    focus()
  }
  const addFiles = useCallback(
    (files: string[]) => {
      setDrafts((prev) => {
        const before = prev[draftKey] || emptyDraft
        return { ...prev, [draftKey]: { ...before, files: [...new Set([...before.files, ...files])] } }
      })
      focus()
    },
    [draftKey, focus],
  )
  const [dragging, setDragging] = useState(false)
  useEffect(() => {
    if (!desktop) return
    const off = getCurrentWebview().onDragDropEvent(({ payload }) => {
      setDragging(payload.type === "enter" || payload.type === "over")
      if (payload.type === "drop") addFiles(payload.paths)
    })
    return () => {
      off.then((unlisten) => unlisten())
    }
  }, [addFiles])
  function configure(patch: Partial<AgentOptions>) {
    setOptions((prev) => ({ ...prev, [agent]: { ...config, ...patch } }))
  }
  function setPermission(mode: Permission) {
    if (mode === "bypassPermissions") {
      if (agent === "claude" || agent === "codex") setBypassPage(page)
      return
    }
    setBypassPage(null)
    configure({ permission: mode, plan: undefined })
  }
  function visit(next: Page, replace = false) {
    setPanel(null)
    setFind(null)
    setBypassPage(null)
    setTimeline((old) => {
      const pages = old.pages.slice(0, old.index + (replace ? 0 : 1))
      return { pages: [...pages, next], index: pages.length }
    })
    focus()
  }
  function newChat(folder = project, selected = agent) {
    localStorage.setItem("agent", selected)
    visit({ id: null, project: folder, agent: selected }, !id)
  }
  function selectChat(c: Chat, query?: string) {
    visit({ id: c.id, project: c.project, agent: c.agent }, id === c.id)
    if (query && c.hit) setFind({ query, turn: c.hit.turn })
  }
  async function forkChat(source: Chat) {
    if (forking || active.current.has(source.id)) return
    setForking(source.id)
    try {
      const fork = await invoke<Chat>("fork_chat", { chat: source.id })
      setLibrary((old) => ({ ...old, chats: [fork, ...old.chats.filter((c) => c.id !== fork.id)] }))
      if (current.current === id) selectChat(fork)
      else setToast("Created " + fork.title)
      refresh().catch(error)
    } catch (reason) {
      error(reason)
    } finally {
      setForking(null)
    }
  }
  function move(offset: number) {
    setFind(null)
    setBypassPage(null)
    setTimeline((old) => ({ ...old, index: Math.max(0, Math.min(old.index + offset, old.pages.length - 1)) }))
  }
  function requireDesktop() {
    if (!desktop) setToast("Open the desktop app with bun run dev to use local agents and files.")
    return desktop
  }
  async function addProject() {
    if (!requireDesktop()) return
    try {
      const folder = await invoke<{ path: string; added: boolean } | null>("pick_project")
      if (folder) {
        if (folder.added) void scanNewProject(folder.path)
        await refresh()
        newChat(folder.path)
      }
    } catch (e) {
      error(e)
    }
  }
  async function pickFiles() {
    if (requireDesktop()) invoke<string[]>("pick_files").then(addFiles).catch(error)
  }
  function forget(test: (p: Page) => boolean) {
    if (test(page)) setFind(null)
    setTimeline((old) => {
      const pages = old.pages.filter((p) => !test(p))
      const index = pages.indexOf(old.pages[old.index])
      if (index >= 0) return { pages, index }
      return { pages: [...pages, { id: null, project: null, agent }], index: pages.length }
    })
  }
  async function remove(path: string) {
    try {
      await invoke("remove_project", { path })
      forget((p) => p.project === path)
      await refresh()
      setPanel(null)
    } catch (e) {
      error(e)
    }
  }
  async function edit(c: Chat, action: string, title = "") {
    try {
      await invoke("edit_chat", { chat: c.id, action, title })
      if (action === "delete" || action === "hide") {
        usage.forget(c.id)
        forget((p) => p.id === c.id)
        setDrafts((old) => {
          const next = { ...old }
          delete next[c.id]
          return next
        })
        setThreads((old) => {
          const next = { ...old }
          delete next[c.id]
          return next
        })
      }
      await refresh()
      setPanel((open) => open === panel ? null : open)
    } catch (e) {
      error(e)
    }
  }
  async function send(message = draft.text, files = draft.files, selection = draft.badges) {
    if (id && id === forking) return error("Wait for the chat to finish forking.")
    const { prompt, badges } = trimPrompt(message, selection)
    if (!prompt || !requireDesktop() || !turns || (id && active.current.has(id))) return
    if (!paths[agent]) {
      setPanel({ type: "settings" })
      return
    }
    const chatId = id ?? crypto.randomUUID()
    const turnId = crypto.randomUUID()
    const startedAt = performance.now()
    const replaces = draft.edit?.id ?? null
    if (replaces && replaces !== lastTurn?.id) return error("The last message has changed.")
    const turn: Turn = { id: turnId, replaces, prompt, badges, files, blocks: [], error: null, stopped: false }
    active.current.add(chatId)
    if (draft.edit) cancelEdit()
    else setDraft(emptyDraft)
    setRuns((old) => ({ ...old, [chatId]: { id: turnId, startedAt, starting: true } }))
    setThreads((old) => ({ ...old, [chatId]: [...turns, turn] }))
    if (!id) {
      const preview: Chat = {
        id: chatId,
        external: false,
        project,
        agent,
        title: Array.from(prompt.replace(/\s+/gu, " ")).slice(0, 36).join("").trimEnd(),
        pinned: false,
        updated: Date.now() / 1000,
      }
      setLibrary((old) => ({ ...old, chats: [preview, ...old.chats] }))
      visit(preview, true)
      if (page === bypassPage) setBypassPage(preview)
    }
    function updateTurn(change: (t: Turn) => Turn) {
      setThreads((old) => {
        const thread = old[chatId]
        if (thread?.at(-1)?.id !== turnId) return old
        return { ...old, [chatId]: [...thread.slice(0, -1), change(thread[thread.length - 1])] }
      })
    }
    const events = new Channel<AgentEvent>()
    let finished = false
    events.onmessage = (evt) => {
      if (finished) return
      if (evt.kind === "contextUsage" || evt.kind === "weeklyUsage") {
        usage.record(chatId, evt)
      } else if (evt.kind === "ready" || evt.kind === "approval") {
        setRuns((old) => ({
          ...old,
          [chatId]: { ...old[chatId], starting: false, approval: evt.kind === "approval" ? evt : undefined },
        }))
      } else {
        updateTurn((t) => ({ ...t, blocks: applyBlockEvent(t.blocks, evt) }))
      }
    }
    try {
      const { model, effort } = config
      const systemPrompt = systemPrompts[agent]?.trim() || undefined
      const final = await invoke<Turn>("send", {
        request: {
          chat: chatId, turn: turnId, replaces, project, agent, prompt, systemPrompt,
          badges, files, model, effort, permission,
        },
        events,
      })
      updateTurn(() => final)
    } catch (e) {
      updateTurn((t) => ({ ...t, error: String(e) }))
    } finally {
      finished = true
      active.current.delete(chatId)
      setRuns((old) => {
        const copy = { ...old }
        delete copy[chatId]
        return copy
      })
      if (current.current !== chatId) setUnread((old) => new Set([...old, chatId]))
      refresh().catch(error)
    }
  }
  function stop() {
    if (!id || !running) return
    setRuns((old) => ({ ...old, [id]: { ...running, stopping: true } }))
    invoke("stop", { chat: id }).catch((e) => {
      setRuns((old) => (old[id]?.id === running.id ? { ...old, [id]: { ...old[id], stopping: false } } : old))
      error(e)
    })
  }
  function answer(allow: boolean, text = "") {
    invoke("answer", { chat: id, answer: { id: running?.approval?.id, allow, text } }).catch(error)
  }
  return {
    ...library,
    updater,
    scans,
    historyError: historyFailure?.chat === id ? historyFailure.message : null,
    retryHistory: () => retry((n) => n + 1),
    paths,
    detect,
    panel,
    setPanel,
    find,
    findInput,
    openFind,
    closeFind,
    toast,
    setToast,
    error,
    theme,
    setTheme,
    sidebar,
    setSidebar,
    back: timeline.index > 0,
    forward: timeline.index < timeline.pages.length - 1,
    move,
    newChat,
    selectChat,
    forkChat,
    forking,
    addProject,
    remove,
    edit,
    chat,
    agent,
    project,
    branch,
    id,
    draft,
    setDraft,
    editableTurn,
    editLast,
    cancelEdit,
    input,
    focus,
    pickFiles,
    dragging,
    config,
    usage,
    configure,
    systemPrompts,
    setSystemPrompts,
    permission,
    setPermission,
    turns,
    runs,
    running,
    unread,
    send,
    stop,
    answer,
  }
}

export type Workspace = ReturnType<typeof useWorkspace>
