import { useEffect, useRef, useState } from "react"
import { Check, Folder, Monitor, Moon, RefreshCw, Search, Sun, X } from "lucide-react"
import { invoke } from "@tauri-apps/api/core"
import { agentIds, agents, desktop, fileName, type Chat, type Library, type Workspace } from "./workspace"
import { Logo } from "./controls"

function SystemPrompts({ w }: { w: Workspace }) {
  const [agent, setAgent] = useState(w.agent)
  const name = agents[agent].name
  const prompt = w.systemPrompts[agent] ?? ""
  function update(text: string) {
    w.setSystemPrompts((current) => ({ ...current, [agent]: text || undefined }))
  }
  return (
    <section className="system-prompts">
      <div className="preference">
        <label htmlFor="system-prompt">System prompt</label>
        <div className="segmented" role="group" aria-label="Choose an agent to configure">
          {agentIds.map((id) => (
            <button key={id} aria-pressed={agent === id} onClick={() => setAgent(id)}>
              {agents[id].name}
            </button>
          ))}
        </div>
      </div>
      <textarea
        key={agent}
        id="system-prompt"
        aria-label={name + " system prompt"}
        value={prompt}
        rows={5}
        placeholder={`Give ${name} instructions for every chat…`}
        onChange={(event) => update(event.currentTarget.value)}
      />
      <div className="prompt-footer">
        <span>Saved automatically on this device. Applies from your next message.</span>
        <button disabled={!prompt} onClick={() => update("")}>Clear</button>
      </div>
    </section>
  )
}

function Settings({ w }: { w: Workspace }) {
  const [checking, setChecking] = useState(false)
  const { updater } = w
  return (
    <>
      <h2>Settings</h2>
      <div className="preference">
        <strong>Appearance</strong>
        <div className="segmented">
          {(["system", "light", "dark"] as const).map((theme) => (
            <button key={theme} aria-pressed={w.theme === theme} onClick={() => w.setTheme(theme)}>
              {theme === "system" ? <Monitor /> : theme === "light" ? <Sun /> : <Moon />}
              {theme}
            </button>
          ))}
        </div>
      </div>
      {desktop && (
        <div className="preference">
          <div>
            <strong>Hive {updater.version}</strong>
            <p role="status">
              {updater.installed ? `Version ${updater.installed} is ready.` : updater.status}
            </p>
          </div>
          {updater.installed ? (
            <button className="primary" onClick={updater.restart}>Restart Hive</button>
          ) : (
            <button className="secondary" disabled={updater.busy} onClick={updater.check}>
              <RefreshCw className={updater.busy ? "spin" : ""} size={13} />
              {updater.busy ? (updater.status ? "Updating…" : "Checking…") : "Check for Updates"}
            </button>
          )}
        </div>
      )}
      <div className="preference">
        <strong>Local agents</strong>
        <button
          className="secondary"
          disabled={checking}
          onClick={async () => {
            setChecking(true)
            try {
              await w.detect()
            } catch (e) {
              w.error(e)
            }
            setTimeout(() => setChecking(false), 500)
          }}
        >
          <RefreshCw className={checking ? "spin" : ""} size={13} />
          Refresh
        </button>
      </div>
      <div className="agent-settings">
        {agentIds.map((a) => (
          <div className="installed" key={a}>
            <Logo agent={a} size={22} />
            <div>
              <strong>{agents[a].name}</strong>
              <p title={w.paths[a] ?? ""} className="ellipsis">
                {w.paths[a] || "Install " + agents[a].binary + " and sign in from Terminal."}
              </p>
            </div>
            {w.paths[a] ? (
              <span>
                <Check size={14} />
                Installed
              </span>
            ) : (
              <span>Not found</span>
            )}
          </div>
        ))}
      </div>
      <SystemPrompts w={w} />
      <p>Each agent uses its own CLI sign-in and permissions. Only open project folders you trust.</p>
      <p>Chats are saved on this computer. Messages and file references go to the agent you choose.</p>
    </>
  )
}

function SearchChats({ w }: { w: Workspace }) {
  const [query, setQuery] = useState("")
  const [results, setResults] = useState<Chat[]>(w.chats)
  const [index, setIndex] = useState(0)
  const current = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    let live = true
    if (!query || !desktop) {
      setResults(w.chats)
      return
    }
    const timer = setTimeout(() => {
      invoke<Library>("library", { query })
        .then((data) => {
          if (live) {
            setResults(data.chats)
            setIndex(0)
          }
        })
        .catch(w.error)
    }, 120)
    return () => {
      live = false
      clearTimeout(timer)
    }
  }, [query, w.chats, w.error])
  useEffect(() => {
    current.current?.scrollIntoView({ block: "nearest" })
  }, [index])
  return (
    <div className="search-panel">
      <div className="search-field">
        <Search size={18} />
        <input
          autoFocus
          value={query}
          aria-label="Search chats"
          placeholder="Search chats and messages"
          onChange={(e) => {
            setQuery(e.target.value)
            setIndex(0)
          }}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault()
              setIndex((i) => Math.max(0, Math.min(results.length - 1, i + (e.key === "ArrowDown" ? 1 : -1))))
            } else if (e.key === "Enter" && results[index]) w.selectChat(results[index])
          }}
        />
      </div>
      <div className="results">
        {!results.length && <p>{query ? "No matching chats" : "Your chats will appear here."}</p>}
        {results.map((c, i) => (
          <button
            className={index === i ? "selected" : ""}
            key={c.id}
            ref={index === i ? current : null}
            onClick={() => w.selectChat(c)}
          >
            <Logo agent={c.agent} />
            <span className="ellipsis">{c.title}</span>
            {c.project && (
              <small className="ellipsis">
                <Folder size={13} />
                {fileName(c.project)}
              </small>
            )}
          </button>
        ))}
      </div>
    </div>
  )
}

export function Panels({ w }: { w: Workspace }) {
  const panel = w.panel!
  const dialog = useRef<HTMLDialogElement>(null)
  const [title, setTitle] = useState(panel.type === "rename" ? panel.chat.title : "")
  const close = () => {
    w.setPanel(null)
    w.focus()
  }
  useEffect(() => {
    const d = dialog.current!
    d.showModal()
    return () => d.close()
  }, [])
  return (
    <dialog
      className={panel.type}
      ref={dialog}
      aria-label={panel.type}
      onCancel={close}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) close()
      }}
    >
      <div className="modal-body">
        <button className="icon close" title="Close" onClick={close}>
          <X size={17} />
        </button>
        {panel.type === "settings" ? (
          <Settings w={w} />
        ) : panel.type === "search" ? (
          <SearchChats w={w} />
        ) : (
          <form
            onSubmit={(e) => {
              e.preventDefault()
              if (panel.type === "remove") w.remove(panel.path)
              if (panel.type === "rename" || panel.type === "delete") w.edit(panel.chat, panel.type, title)
            }}
          >
            {panel.type === "rename" && (
              <>
                <h2>Rename chat</h2>
                <label htmlFor="title">
                  Chat name <span className="danger">*</span>
                </label>
                <input
                  id="title"
                  autoFocus
                  required
                  maxLength={120}
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                />
              </>
            )}
            {panel.type === "delete" && (
              <>
                <h2>Delete chat?</h2>
                <p>
                  This removes “{panel.chat.title}” from this app. The CLI may keep its own history. Files
                  stay on disk.
                </p>
              </>
            )}
            {panel.type === "remove" && (
              <>
                <h2>Remove project?</h2>
                <p>This removes “{fileName(panel.path)}” from the sidebar. Files stay on disk.</p>
              </>
            )}
            <div className="actions">
              <button type="button" className="secondary" onClick={close}>
                Cancel
              </button>
              <button
                className={panel.type === "rename" ? "primary" : "destructive"}
                disabled={panel.type === "rename" && !title.trim()}
              >
                {panel.type === "rename" ? "Save" : panel.type === "remove" ? "Remove" : "Delete"}
              </button>
            </div>
          </form>
        )}
        {w.toast && <p className="danger">{w.toast}</p>}
      </div>
    </dialog>
  )
}
