import { useEffect, useLayoutEffect, useRef, useState } from "react"
import type { EditorState } from "@codemirror/state"
import { createPortal } from "react-dom"
import { invoke } from "@tauri-apps/api/core"
import { Blocks, Command, CornerDownLeft, SquareTerminal } from "lucide-react"
import { agents, desktop, type Workspace } from "./workspace"
import { complete, editorToken, type Badge } from "./badges"
import { choiceText, choicesFor, matchesFor, type Choice, type Entry, type Token } from "./completions"

const cache = new Map<string, { expires: number; request: Promise<Entry[]> }>()

function loadEntries(
  key: string,
  agent: Workspace["agent"],
  project: string | null,
  chat: string | null,
  skillsOnly: boolean,
) {
  const hit = cache.get(key)
  if (hit && hit.expires > Date.now()) return hit.request
  for (const [scope, entry] of cache) {
    if (entry.expires <= Date.now()) cache.delete(scope)
  }
  const request = invoke<Entry[]>("completions", { agent, project, chat, skillsOnly }).catch((e) => {
    cache.delete(key)
    throw e
  })
  cache.set(key, { expires: Date.now() + 60_000, request })
  return request
}

type Results = { key: string; entries: Entry[]; error?: string }

type ListProps = {
  anchor: Workspace["input"]
  token: Token
  items: Choice[]
  label: string
  note: string
  selected: number
  select: (i: number) => void
  pick: (choice: Choice) => void
}

function CommandMenu({ anchor, token, items, label, note, selected, select, pick }: ListProps) {
  const menu = useRef<HTMLDivElement>(null)
  const list = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const parent = anchor.current?.dom.closest(".composer")
    const popup = menu.current
    if (!parent || !popup) return
    const position = () => {
      const rect = parent.getBoundingClientRect()
      const above = rect.top - 16
      const below = innerHeight - rect.bottom - 16
      const up = above >= 275 || above >= below
      popup.style.left = rect.left + "px"
      popup.style.width = Math.min(510, rect.width) + "px"
      popup.style.maxHeight = Math.max(0, Math.min(325, up ? above : below)) + "px"
      popup.style.top = up ? "auto" : rect.bottom + 6 + "px"
      popup.style.bottom = up ? innerHeight - rect.top + 6 + "px" : "auto"
    }
    position()
    const observer = new ResizeObserver(position)
    observer.observe(parent)
    observer.observe(document.body)
    window.addEventListener("resize", position)
    const welcome = parent.closest(".welcome")
    welcome?.addEventListener("scroll", position)
    return () => {
      observer.disconnect()
      window.removeEventListener("resize", position)
      welcome?.removeEventListener("scroll", position)
    }
  }, [anchor])
  useLayoutEffect(() => {
    list.current?.children[selected]?.scrollIntoView({ block: "nearest" })
  }, [selected, token.query, items.length])

  return createPortal(
    <div className="command-popup" ref={menu} onMouseDown={(e) => e.preventDefault()}>
      <div className="command-heading">
        <span>{token.prefix === "$" ? "Skills" : "Commands & skills"}</span>
        <span>{label}</span>
      </div>
      <div className="command-list" id="composer-choices" role="listbox" aria-label="Suggestions" ref={list}>
        {items.map((item, index) => {
          const Icon = item.action ? Command : item.kind === "command" ? SquareTerminal : Blocks
          return (
            <button
              type="button"
              tabIndex={-1}
              role="option"
              id={"choice-" + index}
              key={item.kind + ":" + item.name}
              aria-selected={index === selected}
              title={item.description}
              onMouseMove={() => select(index)}
              onClick={() => pick(item)}
            >
              <Icon size={16} />
              <span className="choice-name ellipsis">{choiceText(item, token.prefix)}</span>
              {item.hint && <span className="choice-hint ellipsis">{item.hint}</span>}
              <span className="choice-detail ellipsis">{item.description}</span>
              {index === selected && <CornerDownLeft size={13} />}
            </button>
          )
        })}
        {note && (
          <div className="command-note" role="status">
            {note}
          </div>
        )}
      </div>
      {!!items.length && (
        <div className="command-help">
          <kbd>↑ ↓</kbd>Navigate<kbd>Tab</kbd>Insert<kbd>Esc</kbd>Close
        </div>
      )}
    </div>,
    document.body,
  )
}

export function useCompletions(w: Workspace) {
  const { input, agent, project, id, draft, running } = w
  const modelButton = useRef<HTMLButtonElement>(null)
  const permissionsButton = useRef<HTMLButtonElement>(null)
  const [token, setToken] = useState<Token | null>(null)
  const [selected, select] = useState(0)
  const [results, setResults] = useState<Results>()
  const skillsOnly = token?.prefix === "$" && (agent === "antigravity" || agent === "opencode")
  const key = JSON.stringify([agent, project, project ? null : id, skillsOnly])
  const available = desktop && !!w.paths[agent]
  const active = !!token && available

  useEffect(() => {
    if (!active) return
    let live = true
    const timer = setTimeout(
      () => {
        loadEntries(key, agent, project, id, skillsOnly).then(
          (entries) => {
            if (live) setResults({ key, entries })
          },
          (error) => {
            if (live) setResults({ key, entries: [], error: String(error) })
          },
        )
      },
      cache.has(key) ? 0 : 100,
    )
    return () => {
      live = false
      clearTimeout(timer)
    }
  }, [active, key, agent, project, id, skillsOnly])

  const catalog = results?.key === key ? results : undefined
  const choices = choicesFor(agent, catalog?.entries ?? [], !!running)
  const items = token ? matchesFor(choices, token) : []
  const current = Math.min(selected, Math.max(0, items.length - 1))
  const note = catalog?.error
    ? "Couldn’t load agent commands. " + catalog.error
    : active && !catalog
      ? "Loading suggestions…"
      : !items.length
        ? "No matches"
        : ""

  function update(state: EditorState) {
    const next = editorToken(state)
    if (next?.query !== token?.query || next?.start !== token?.start || next?.prefix !== token?.prefix)
      select(0)
    setToken(next)
  }

  function replace(range: Token, value: string, choice?: Choice) {
    const view = input.current
    if (!view) return
    setToken(null)
    view.dispatch(complete(view.state, range, value, choice))
    if (value) view.focus()
  }

  function pick(item: Choice, range = token) {
    if (!range) return
    if (!item.action) {
      replace(range, choiceText(item, range.prefix), item)
      return
    }
    replace(range, item.action === "skills" ? "$" : "")
    switch (item.action) {
      case "model":
        modelButton.current?.click()
        break
      case "permissions":
        permissionsButton.current?.click()
        break
      case "settings":
        w.setPanel({ type: "settings" })
        break
      case "resume":
        w.setPanel({ type: "search" })
        break
      case "files":
        w.pickFiles()
        break
      case "new":
        w.newChat()
        break
      case "stop":
        w.stop()
        break
    }
  }

  function submit() {
    const text = draft.text.trim()
    const action = choices.find((c) => c.action && "/" + c.name === text)
    if (action) {
      pick(action, { prefix: "/", start: 0, end: draft.text.length, query: text.slice(1) })
      return
    }
    if (running) return
    setToken(null)
    if (agent === "codex" && /^\/(compact|review)(?:\s|$)/.test(text)) {
      if (draft.files.length) return w.error("Send files separately from Codex commands.")
      if (text.startsWith("/compact") && text !== "/compact")
        return w.error("Codex /compact takes no arguments.")
      if (text === "/compact" && !id) return w.error("Start a conversation before using /compact.")
    }
    const first = text.split(/\s/, 1)[0]
    const command = choices.find((item) => item.kind !== "skill" && "/" + item.name === first)
    const badges = draft.badges
    if (command && !command.action && !badges.some((badge) => draft.text[badge.from] === "/")) {
      const from = draft.text.indexOf("/")
      const kind: Badge["kind"] = command.kind === "command" ? "command" : "skill"
      w.send(draft.text, draft.files, [{ from, to: from + command.name.length + 1, kind }, ...badges])
    } else {
      w.send()
    }
  }

  function keyDown(e: KeyboardEvent) {
    if (e.isComposing) return
    if (token && e.key === "Escape") {
      e.preventDefault()
      e.stopPropagation()
      setToken(null)
      return
    }
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && !e.shiftKey) {
      e.preventDefault()
      submit()
      return
    }
    if (e.shiftKey || e.metaKey || e.ctrlKey || e.altKey) return
    if (token && items.length && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      e.preventDefault()
      select((current + (e.key === "ArrowUp" ? -1 : 1) + items.length) % items.length)
      return
    }
    if (e.key !== "Enter" && e.key !== "Tab") return
    if (active && !catalog && !items.length) {
      e.preventDefault()
      return
    }
    const item = items[current]
    if (token && item) {
      e.preventDefault()
      const value = choiceText(item, token.prefix)
      if (e.key === "Tab") replace(token, value, item)
      else if (!item.action && draft.text.trim() === value && token.prefix === "/") submit()
      else pick(item)
    } else if (e.key === "Enter") {
      e.preventDefault()
      submit()
    }
  }

  return {
    modelButton,
    permissionsButton,
    submit,
    expanded: !!token,
    activeOption: items.length ? "choice-" + current : undefined,
    update,
    onBlur: () => setToken(null),
    keyDown,
    menu: token && (
      <CommandMenu
        anchor={input}
        token={token}
        items={items}
        label={agents[agent].name}
        note={note}
        selected={current}
        select={select}
        pick={pick}
      />
    ),
  }
}
