import { useState, type ReactNode } from "react"
import { invoke } from "@tauri-apps/api/core"
import {
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  CircleAlert,
  Ellipsis,
  Folder,
  FolderOpen,
  FolderPlus,
  EyeOff,
  History,
  LoaderCircle,
  PanelLeft,
  Pencil,
  Pin,
  PinOff,
  Plus,
  RefreshCw,
  Search,
  Settings2,
  Settings,
  SquarePen,
  Trash2,
  X,
} from "lucide-react"
import { agents, agentIds, fileName, desktop, type Chat, type Workspace } from "./workspace"
import { Logo, Menu } from "./controls"
import { macOS, openFolderLabel, shortcut } from "./platform"
import hiveIcon from "../src-tauri/icons/64x64.png"

function age(timestamp: number) {
  const seconds = Date.now() / 1000 - timestamp
  if (seconds < 60) return "now"
  if (seconds < 3600) return Math.floor(seconds / 60) + "m"
  if (seconds < 86400) return Math.floor(seconds / 3600) + "h"
  if (seconds < 604800) return Math.floor(seconds / 86400) + "d"
  return new Date(timestamp * 1000).toLocaleDateString(undefined, { month: "short", day: "numeric" })
}

export function Navigation({ w }: { w: Workspace }) {
  return (
    <div className="navigation" data-tauri-drag-region>
      {(!desktop || !macOS) && <img src={hiveIcon} alt="Hive" width={28} height={28} draggable={false} />}
      <button className="icon toggle" title={`Toggle sidebar (${shortcut("B")})`} onClick={() => w.setSidebar(!w.sidebar)}>
        <PanelLeft />
      </button>
      <button className="icon" title={`Back (${shortcut("[")})`} disabled={!w.back} onClick={() => w.move(-1)}>
        <ChevronLeft />
      </button>
      <button className="icon" title={`Forward (${shortcut("]")})`} disabled={!w.forward} onClick={() => w.move(1)}>
        <ChevronRight />
      </button>
    </div>
  )
}

export function ChatMenu({ w, chat }: { w: Workspace; chat: Chat }) {
  if (chat.external)
    return (
      <Menu className="icon more" label="Chat options" align="end" trigger={<Ellipsis />}>
        <button onClick={() => w.edit(chat, "hide")}>
          <EyeOff />
          Hide from Hive
        </button>
      </Menu>
    )
  return (
    <Menu className="icon more" label="Chat options" align="end" trigger={<Ellipsis />}>
      <button onClick={() => w.edit(chat, "pin")}>
        {chat.pinned ? <PinOff /> : <Pin />}
        {chat.pinned ? "Unpin" : "Pin"}
      </button>
      <button onClick={() => w.setPanel({ type: "rename", chat })}>
        <Pencil />
        Rename
      </button>
      <button
        className="danger"
        disabled={!!w.runs[chat.id]}
        onClick={() => w.setPanel({ type: "delete", chat })}
      >
        <Trash2 />
        Delete chat
      </button>
    </Menu>
  )
}

function ChatRow({ w, chat }: { w: Workspace; chat: Chat }) {
  const run = w.runs[chat.id]
  return (
    <div className={"side-row thread-row" + (chat.id === w.id ? " selected" : "")}>
      <button
        className="row-body"
        title={chat.external ? `Continue in ${agents[chat.agent].name} · ${chat.title}` : chat.title}
        onClick={() => w.selectChat(chat)}
      >
        <Logo agent={chat.agent} size={15} />
        <span className="ellipsis">{chat.title}</span>
        {chat.external && <History className="external-chat" size={13} aria-label="From agent history" />}
        {run?.approval ? (
          <CircleAlert className="attention" size={14} />
        ) : run ? (
          <LoaderCircle className="spin" size={14} />
        ) : w.unread.has(chat.id) ? (
          <span className="unread" />
        ) : (
          <span className="age">{age(chat.updated)}</span>
        )}
      </button>
      <ChatMenu w={w} chat={chat} />
    </div>
  )
}

function Section({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  const [open, setOpen] = useState(true)
  return (
    <section>
      <div className="section-title">
        <button onClick={() => setOpen(!open)} aria-expanded={open}>
          {title}
          <ChevronDown className={open ? "" : "collapsed"} size={13} />
        </button>
        {action}
      </div>
      {open && children}
    </section>
  )
}

function Project({ w, path }: { w: Workspace; path: string }) {
  const [open, setOpen] = useState(false)
  const [expanded, setExpanded] = useState(false)
  const scan = w.scans[path]
  const all = w.chats.filter((c) => c.project === path)
  const chats = all.filter((c) => !c.pinned)
  const hasSavedChats = all.some((c) => !c.external)
  const recent = chats.filter((c, i) => i < 6 || !c.external || c.id === w.id)
  const visible = expanded ? chats : recent
  return (
    <div className="project">
      <div className={"side-row project-row" + (!w.id && w.project === path ? " selected" : "")}>
        <button
          className="row-body"
          title={path}
          aria-expanded={open}
          onClick={() => {
            setOpen(!open)
            if (!open && !scan) void w.scan(path)
          }}
        >
          <Folder size={16} className="project-icon" />
          <ChevronDown size={14} className={"project-chevron" + (!open ? " collapsed" : "")} />
          <span className="ellipsis">{fileName(path)}</span>
        </button>
        <div className="project-actions">
          {scan?.pending && <LoaderCircle className="spin" size={13} aria-label="Finding chats" />}
          <Menu className="icon" label="Project options" trigger={<Ellipsis />}>
            <button
              disabled={!!scan}
              onClick={() => {
                setOpen(true)
                void w.scan(path, true)
              }}
            >
              <RefreshCw />
              {scan?.pending ? "Finding chats…" : scan ? "Checked this session" : "Refresh chats"}
            </button>
            {scan?.failures.map((failure) => (
              <p key={failure} className="menu-note">
                {failure}
              </p>
            ))}
            <button onClick={() => invoke("open_folder", { project: path, chat: "" }).catch(w.error)}>
              <FolderOpen />
              {openFolderLabel}
            </button>
            <button
              disabled={hasSavedChats}
              title={hasSavedChats ? "Remove saved chats first" : ""}
              onClick={() => w.setPanel({ type: "remove", path })}
            >
              <X />
              Remove project
            </button>
          </Menu>
          <button className="icon" title="New chat in project" onClick={() => w.newChat(path)}>
            <SquarePen />
          </button>
        </div>
      </div>
      {open && (
        <div className="project-chats">
          {!chats.length && !scan?.pending && (
            <p className="empty-note">
              {scan?.failures.length ? "Couldn’t check all agents" : "No chats yet"}
            </p>
          )}
          {visible.map((c) => (
            <ChatRow key={c.id} w={w} chat={c} />
          ))}
          {recent.length < chats.length && (
            <button className="side-row more-chats" onClick={() => setExpanded(!expanded)}>
              {expanded ? "Show less" : `Show ${chats.length - visible.length} more`}
            </button>
          )}
        </div>
      )}
    </div>
  )
}

export function Sidebar({ w }: { w: Workspace }) {
  const pinned = w.chats.filter((c) => c.pinned)
  const chats = w.chats.filter((c) => !c.pinned && !c.project)
  return (
    <aside>
      <Navigation w={w} />
      <nav>
        <button
          className={"side-row primary-row" + (!w.id && !w.project ? " selected" : "")}
          onClick={() => w.newChat(null)}
        >
          <SquarePen />
          New chat<kbd>{shortcut("N")}</kbd>
        </button>
        <button className="side-row primary-row" onClick={() => w.setPanel({ type: "search" })}>
          <Search />
          Search<kbd>{shortcut("K")}</kbd>
        </button>
      </nav>
      <div className="side-scroll">
        <Section
          title="Agents"
          action={
            <button className="icon" title="Manage agents" onClick={() => w.setPanel({ type: "settings" })}>
              <Settings2 />
            </button>
          }
        >
          {agentIds.map((agent) => {
            const missing = w.paths[agent] === null
            return (
              <button
                className="side-row agent"
                key={agent}
                title={missing ? "View setup" : "New chat with " + agents[agent].name}
                onClick={() => (missing ? w.setPanel({ type: "settings" }) : w.newChat(w.project, agent))}
              >
                <Logo agent={agent} />
                {agents[agent].name}
                {w.paths[agent] !== undefined && (
                  <span
                    aria-label={missing ? "Not installed" : "Installed"}
                    className={"indicator" + (missing ? " missing" : "")}
                  />
                )}
              </button>
            )
          })}
        </Section>
        {!!pinned.length && (
          <Section title="Pinned">
            {pinned.map((c) => (
              <ChatRow key={c.id} w={w} chat={c} />
            ))}
          </Section>
        )}
        <Section
          title="Projects"
          action={
            <button className="icon" title={`Add project (${shortcut("O")})`} onClick={w.addProject}>
              <FolderPlus />
            </button>
          }
        >
          {w.projects.length ? (
            w.projects.map((path) => <Project key={path} w={w} path={path} />)
          ) : (
            <button className="side-row muted" onClick={w.addProject}>
              <Plus />
              Add project
            </button>
          )}
        </Section>
        <Section title="Chats">
          {chats.map((c) => (
            <ChatRow key={c.id} w={w} chat={c} />
          ))}
          {!chats.length && <p className="empty-note">No chats yet</p>}
        </Section>
      </div>
      <footer>
        <button className="side-row" onClick={() => w.setPanel({ type: "settings" })}>
          <Settings />
          Settings<kbd>{shortcut(",")}</kbd>
        </button>
      </footer>
    </aside>
  )
}
