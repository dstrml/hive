import { useEffect, useState, type CSSProperties, type RefObject } from "react"
import { invoke } from "@tauri-apps/api/core"
import {
  ArrowUp,
  Blocks,
  Bug,
  Check,
  ChevronDown,
  File,
  Folder,
  FolderPlus,
  GitBranch,
  HardDrive,
  ListChecks,
  Pencil,
  Plus,
  RotateCcw,
  ShieldAlert,
  ShieldCheck,
  ShieldHalf,
  ShieldOff,
  Sparkles,
  Square,
  X,
} from "lucide-react"
import { agentIds, agents, desktop, fileName, type Agent, type Approval, type Permission, type Workspace } from "./workspace"
import { Logo, Menu } from "./controls"
import { useCompletions } from "./CommandMenu"
import { PromptInput } from "./PromptInput"
import { useDictation } from "./Dictation"
import { UsageRings } from "./UsageRings"
import hiveIcon from "../src-tauri/icons/128x128@2x.png"
import { shortcut } from "./platform"

function ProjectPicker({ w }: { w: Workspace }) {
  const name = w.project ? fileName(w.project) : "No project"
  const trigger = (
    <>
      <Folder size={15} />
      <span className="ellipsis">{name}</span>
    </>
  )
  if (w.id)
    return (
      <span className="context" title={w.project ?? "Local chat folder"}>
        {trigger}
      </span>
    )
  return (
    <Menu
      className="context"
      label="Select project"
      placement="above"
      trigger={
        <>
          {trigger}
          <ChevronDown size={13} />
        </>
      }
    >
      <span className="menu-title">Work in</span>
      <button onClick={() => w.newChat(null)}>
        <HardDrive />
        No project{!w.project && <Check className="end" />}
      </button>
      {w.projects.map((path) => (
        <button key={path} title={path} onClick={() => w.newChat(path)}>
          <Folder />
          <span className="ellipsis">{fileName(path)}</span>
          {w.project === path && <Check className="end" />}
        </button>
      ))}
      <hr />
      <button onClick={w.addProject}>
        <FolderPlus />
        Add project<kbd>{shortcut("O")}</kbd>
      </button>
    </Menu>
  )
}

type Model = {
  id: string
  name: string
  isDefault: boolean
  efforts: string[] | null
  defaultEffort: string | null
}
const catalog = new Map<Agent, Model[]>()

function modelLabel(id: string, name?: string) {
  if (!id) return "Default model"
  const claude = id.match(/^claude-([a-z]+)-(\d+)-(\d+)(?:-\d{8})?(\[1m\])?$/i)
  if (claude) {
    const [, family, major, minor, context] = claude
    if (!name || name === id || /^default\b/i.test(name) || name.toLowerCase() === family) {
      const title = family[0].toUpperCase() + family.slice(1)
      return `${title} ${major}.${minor}${context ? " (1M)" : ""}`
    }
  }
  if (name && name !== id) return name
  if (!/^gpt-\d/.test(id)) return id
  return id.replace(/^gpt|-[a-z]/g, (part) => part.toUpperCase())
}

const effortLabels: Record<string, string> = {
  low: "Low",
  medium: "Medium",
  high: "High",
  xhigh: "X-High",
  max: "Max",
  ultra: "Ultra",
}

function EffortSlider({ w, model }: { w: Workspace; model?: Model }) {
  const levels = model?.efforts
    ? Object.keys(effortLabels).filter((level) => model.efforts?.includes(level))
    : ["low", "medium", "high", "xhigh"]
  if (levels.length < 2) return null

  const effort = w.config.effort
  const index = Math.max(0, levels.indexOf(effort || model?.defaultEffort || "medium"))
  const label = effortLabels[effort] ?? "Default"
  return (
    <>
      <hr />
      <div className="effort">
        <div className="effort-heading">
          <label htmlFor="reasoning">Reasoning</label>
          <button
            data-keep
            disabled={!effort}
            title={effort ? "Reset to default" : "Use the CLI default"}
            aria-label={effort ? "Reset reasoning to default" : "Default reasoning"}
            onClick={() => w.configure({ effort: "" })}
          >
            {effort && <RotateCcw />}
            {label}
          </button>
        </div>
        <div className="effort-slider" style={{ "--progress": index / (levels.length - 1) } as CSSProperties}>
          <input
            id="reasoning"
            type="range"
            min={0}
            max={levels.length - 1}
            step={1}
            value={index}
            aria-valuetext={label}
            onChange={(e) => w.configure({ effort: levels[e.currentTarget.valueAsNumber] })}
            onClick={(e) => {
              if (!effort) w.configure({ effort: levels[e.currentTarget.valueAsNumber] })
            }}
          />
          <div className="effort-track" aria-hidden="true">
            <div className="effort-dots">
              {levels.map((level, i) => (
                <i key={level} className={i < index ? "filled" : ""} />
              ))}
            </div>
          </div>
        </div>
      </div>
    </>
  )
}

function ModelChoices({ w }: { w: Workspace }) {
  const [items, setItems] = useState(catalog.get(w.agent))
  const [query, setQuery] = useState("")
  useEffect(() => {
    if (!desktop || !w.paths[w.agent]) {
      setItems([])
      return
    }
    if (catalog.has(w.agent)) return
    invoke<Model[]>("models", { agent: w.agent })
      .then((list) => {
        if (list.length) catalog.set(w.agent, list)
        setItems(list)
      })
      .catch(() => setItems([]))
  }, [w.agent, w.paths])
  const filtered = items?.filter((m) =>
    (modelLabel(m.id, m.name) + " " + m.id).toLowerCase().includes(query.trim().toLowerCase()),
  )
  const findModel = (id: string) => items?.find((m) => (id ? m.id === id : m.isDefault))
  function choose(model: string) {
    const selected = findModel(model)
    const levels = selected?.efforts
    const effort = w.config.effort
    w.configure({
      model,
      modelName: model ? modelLabel(model, selected?.name) : undefined,
      effort: levels && !levels.includes(effort) ? "" : effort,
    })
    w.focus()
  }
  return (
    <>
      <div className="model-form">
        <label htmlFor="model">{agents[w.agent].name} model</label>
        <input
          id="model"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Search or enter a model ID"
          autoComplete="off"
          onKeyDown={(e) => {
            if (e.key === "Enter" && query.trim()) choose(filtered?.[0]?.id ?? query.trim())
          }}
        />
      </div>
      <div className="model-options">
        <button onClick={() => choose("")}>
          Default model{!w.config.model && <Check className="end" />}
        </button>
        {filtered?.map((m) => (
          <button key={m.id} title={m.id} onClick={() => choose(m.id)}>
            <span className="ellipsis">{modelLabel(m.id, m.name)}</span>
            {m.id === w.config.model && <Check className="end" />}
          </button>
        ))}
        {!items && <span className="menu-title">Loading models…</span>}
        {query.trim() && !filtered?.some((m) => m.id === query.trim()) && (
          <button onClick={() => choose(query.trim())}>
            <span className="ellipsis">Use “{query.trim()}”</span>
          </button>
        )}
        {!query && items?.length === 0 && (
          <p className="menu-note">No models listed. You can enter a model ID.</p>
        )}
      </div>
      {(w.agent === "codex" || w.agent === "claude") && (
        <EffortSlider w={w} model={findModel(w.config.model)} />
      )}
    </>
  )
}

type PickerProps = { w: Workspace; buttonRef: RefObject<HTMLButtonElement | null> }

function ModelPicker({ w, buttonRef }: PickerProps) {
  const { model, modelName, effort } = w.config
  return (
    <Menu
      buttonRef={buttonRef}
      label="Model and reasoning"
      className="model"
      align="end"
      placement="above"
      trigger={
        <>
          <span className="ellipsis">
            {modelLabel(model, modelName)}
            {effort && " · " + (effortLabels[effort] ?? effort)}
          </span>
          <ChevronDown size={13} />
        </>
      }
    >
      <ModelChoices w={w} />
    </Menu>
  )
}

type PermissionChoice = { mode: Permission; label: string; icon: typeof ShieldCheck; note?: string }
const standard: PermissionChoice = { mode: "default", label: "Default permissions", icon: ShieldCheck }
const dontAsk: PermissionChoice = {
  mode: "dontAsk",
  label: "Don’t ask",
  icon: ShieldOff,
  note: "Deny actions that would need approval.",
}
const permissions: Record<Agent, PermissionChoice[]> = {
  codex: [
    { ...standard, note: "Allow workspace edits. Ask for extra access." },
    { mode: "plan", label: "Read-only", icon: ShieldHalf, note: "Inspect files. Ask before making changes." },
    { mode: "auto", label: "Auto-review", icon: Sparkles, note: "Let Codex review requests for extra access." },
    dontAsk,
    {
      mode: "bypassPermissions",
      label: "Full access",
      icon: ShieldAlert,
      note: "Disable the sandbox and approval prompts for this chat. Use only in an isolated environment.",
    },
  ],
  antigravity: [standard],
  opencode: [standard],
  claude: [
    { ...standard, note: "Ask before most edits and commands." },
    { mode: "acceptEdits", label: "Accept edits", icon: Pencil, note: "Allow local edits and routine file operations." },
    { mode: "auto", label: "Auto", icon: Sparkles, note: "Claude reviews actions on supported models." },
    { mode: "plan", label: "Plan mode", icon: ListChecks, note: "Explore and propose changes first." },
    dontAsk,
    {
      mode: "bypassPermissions",
      label: "Bypass permissions",
      icon: ShieldAlert,
      note: "Skip most checks until you leave this chat. Use only in an isolated environment.",
    },
  ],
}

function Permissions({ w, buttonRef }: PickerProps) {
  const choices = permissions[w.agent]
  const selected = choices.find((choice) => choice.mode === w.permission) ?? choices[0]
  return (
    <Menu
      buttonRef={buttonRef}
      className="context"
      label="Permissions"
      align="end"
      placement="above"
      trigger={
        <>
          <selected.icon size={15} className={selected.mode === "bypassPermissions" ? "danger" : undefined} />
          {selected.label}
          <ChevronDown size={13} />
        </>
      }
    >
      <span className="menu-title">Permissions for {agents[w.agent].name}</span>
      {choices.map(({ mode, label, icon: Icon, note }) => (
        <button
          key={mode}
          className={note ? "permission-choice" : undefined}
          onClick={() => w.setPermission(mode)}
        >
          <Icon className={mode === "bypassPermissions" ? "danger" : undefined} />
          <span>{label}{note && <small>{note}</small>}</span>
          {selected.mode === mode && <Check className="end" />}
        </button>
      ))}
      {w.running ? (
        <p className="menu-note">Changes apply to your next message.</p>
      ) : !selected.note && (
        <p className="menu-note">The CLI controls access. Requests for approval appear in this chat.</p>
      )}
    </Menu>
  )
}

function RequestCard({ w, request }: { w: Workspace; request: Approval }) {
  const [value, setValue] = useState("")
  return (
    <form
      className="request-card"
      onSubmit={(e) => {
        e.preventDefault()
        w.answer(true, value.trim())
      }}
    >
      <strong>{request.title}</strong>
      {request.detail && <pre>{request.detail}</pre>}
      {request.options.map((option) => (
        <button type="button" key={option} className="choice" onClick={() => w.answer(true, option)}>
          {option}
        </button>
      ))}
      {request.question && (
        <input autoFocus placeholder="Your answer" value={value} onChange={(e) => setValue(e.target.value)} />
      )}
      <div className="actions">
        <button type="button" className="secondary" onClick={() => w.answer(false)}>
          {request.question ? "Skip" : "Decline"}
        </button>
        <button type="submit" className="primary" disabled={request.question && !value.trim()}>
          {request.question ? "Send" : "Allow once"}
        </button>
      </div>
    </form>
  )
}

export function Composer({ w }: { w: Workspace }) {
  const { draft, input, agent, running } = w
  const voice = useDictation(w)
  const completions = useCompletions(w)
  return (
    <div className="composer-wrap">
      {running?.approval && !running.stopping && (
        <RequestCard w={w} request={running.approval} key={running.approval.id} />
      )}
      <div
        className="composer"
        onClick={(e) => {
          if (e.target === e.currentTarget) input.current?.focus()
        }}
      >
        {draft.edit && (
          <div
            className="edit-bar"
            title="The agent receives your correction in the same chat. Existing file changes are kept."
          >
            <Pencil size={13} />
            <span>Editing last message</span>
            <button className="end" title="Cancel edit (Esc)" onClick={w.cancelEdit}>
              Cancel
            </button>
          </div>
        )}
        {!!draft.files.length && (
          <div className="files">
            {draft.files.map((path) => (
              <span className="chip" key={path} title={path}>
                <File size={14} />
                <span className="ellipsis">{fileName(path)}</span>
                <button
                  className="icon"
                  title="Remove file"
                  onClick={() => w.setDraft({ files: draft.files.filter((f) => f !== path) })}
                >
                  <X size={13} />
                </button>
              </span>
            ))}
          </div>
        )}
        <PromptInput key={draft.edit?.id} w={w} completions={completions} />
        {completions.menu}
        <div className="composer-actions">
          {voice.active ? (
            <button
              className="icon attach"
              aria-label="Cancel dictation"
              title="Cancel (Esc)"
              onClick={voice.cancel}
            >
              <X size={18} />
            </button>
          ) : (
            <button className="icon attach" title="Reference local files" onClick={w.pickFiles}>
              <Plus size={20} />
            </button>
          )}
          <Menu
            className="agent-picker"
            disabled={voice.active}
            label="Choose agent"
            placement="above"
            trigger={
              <>
                <Logo agent={agent} size={17} />
                {agents[agent].name}
                <ChevronDown size={13} />
              </>
            }
          >
            <span className="menu-title">{w.id ? "Start a new chat with" : "Choose agent"}</span>
            {agentIds.map((a) => (
              <button
                key={a}
                onClick={() => {
                  if (w.paths[a] === null) w.setPanel({ type: "settings" })
                  else w.newChat(w.project, a)
                }}
              >
                <Logo agent={a} />
                {agents[a].name}
                {w.paths[a] === null ? (
                  <small className="end">Set up</small>
                ) : (
                  agent === a && <Check className="end" />
                )}
              </button>
            ))}
          </Menu>
          {!voice.active && <ModelPicker w={w} key={agent} buttonRef={completions.modelButton} />}
          {voice.controls}
          {running ? (
            <button className="send" title="Stop (Esc)" disabled={running.stopping} onClick={w.stop}>
              <Square size={13} strokeWidth={3} fill="currentColor" />
            </button>
          ) : (
            <button
              className="send"
              title={draft.edit ? "Send edit (Enter)" : "Send (Enter)"}
              disabled={voice.active || !draft.text.trim() || !w.turns}
              onClick={completions.submit}
            >
              <ArrowUp size={19} strokeWidth={2.4} />
            </button>
          )}
        </div>
      </div>
      <div className="context-row">
        <ProjectPicker w={w} />
        {w.branch && (
          <span className="context branch" title={w.branch}>
            <GitBranch size={14} />
            <span className="ellipsis">{w.branch}</span>
          </span>
        )}
        <UsageRings w={w} />
        <Permissions w={w} buttonRef={completions.permissionsButton} />
      </div>
    </div>
  )
}

export function Welcome({ w }: { w: Workspace }) {
  const suggestions = [
    {
      title: "Build a feature",
      icon: <Blocks />,
      text: "Help me build a new feature. Here's what I have in mind:\n",
    },
    { title: "Fix a bug", icon: <Bug />, text: "Help me track down and fix this bug:\n" },
    {
      title: "Review code",
      icon: <ListChecks />,
      text: "Review the current changes for bugs, regressions, and missing tests. ",
    },
  ]
  return (
    <div className="welcome">
      <div className="welcome-inner">
        <img className="hive-icon" src={hiveIcon} alt="Hive" width={82} height={82} draggable={false} />
        <h1>What should we work on?</h1>
        <Composer w={w} />
        <div className="suggestions">
          {suggestions.map((s) => (
            <button
              key={s.title}
              onClick={() => {
                w.setDraft({ text: w.draft.text ? w.draft.text + "\n" + s.text : s.text })
                w.focus()
              }}
            >
              {s.icon}
              {s.title}
            </button>
          ))}
        </div>
      </div>
    </div>
  )
}
