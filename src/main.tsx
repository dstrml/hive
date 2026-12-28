import { createRoot } from "react-dom/client"
import { useEffect, useState } from "react"
import { FolderPlus, Paperclip, PanelLeft, SquarePen, X } from "lucide-react"
import { desktop, useWorkspace, type Chat, type Workspace } from "./workspace"
import { macOS, shortcut } from "./platform"
import { FolderActions } from "./controls"
import { Sidebar, Navigation, ChatMenu } from "./Sidebar"
import { Welcome } from "./Composer"
import { Conversation } from "./Conversation"
import { Panels } from "./Panels"
import "./styles.css"

document.addEventListener("contextmenu", (event) => event.preventDefault(), true)

window.addEventListener("keydown", (event) => {
  if ((!event.metaKey && !event.ctrlKey) || event.altKey || event.shiftKey) return
  if (event.key.toLowerCase() !== "a" && event.code !== "KeyA") return
  event.preventDefault()
  event.stopImmediatePropagation()
}, true)

// WebKit can extend a selection past user-select boundaries.
document.addEventListener("selectionchange", () => {
  const selection = document.getSelection()
  if (!selection?.rangeCount || selection.isCollapsed) return
  const range = selection.getRangeAt(0)
  const node = range.commonAncestorContainer
  const parent = node instanceof Element ? node : node.parentElement
  if (parent?.closest("input, textarea, [contenteditable=true], .transcript")) return

  const chat = document.querySelector(".transcript")
  if (!chat || (!chat.contains(range.startContainer) && !chat.contains(range.endContainer))) {
    selection.removeAllRanges()
    return
  }
  const clipped = range.cloneRange()
  if (!chat.contains(range.startContainer)) clipped.setStart(chat, 0)
  if (!chat.contains(range.endContainer)) clipped.setEnd(chat, chat.childNodes.length)
  const backwards = selection.anchorNode === range.endContainer && selection.anchorOffset === range.endOffset
  const { startContainer, startOffset, endContainer, endOffset } = clipped
  if (backwards) selection.setBaseAndExtent(endContainer, endOffset, startContainer, startOffset)
  else selection.setBaseAndExtent(startContainer, startOffset, endContainer, endOffset)
})

function ChatTitle({ chat, w }: { chat: Chat; w: Workspace }) {
  const [editing, setEditing] = useState(false)
  if (!editing) {
    return (
      <button className="chat-title ellipsis" title="Rename chat" onClick={() => setEditing(true)}>
        {chat.title}
      </button>
    )
  }
  return (
    <input
      className="chat-title"
      aria-label="Chat name"
      autoFocus
      maxLength={120}
      defaultValue={chat.title}
      onBlur={(event) => {
        const title = event.currentTarget.value.trim()
        setEditing(false)
        if (title && title !== chat.title) void w.edit(chat, "rename", title)
      }}
      onKeyDown={(event) => {
        if (event.key !== "Enter" && event.key !== "Escape") return
        event.stopPropagation()
        if (event.nativeEvent.isComposing) return
        event.preventDefault()
        if (event.key === "Escape") event.currentTarget.value = chat.title
        event.currentTarget.blur()
        w.focus()
      }}
    />
  )
}

function App() {
  const w = useWorkspace()
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (w.panel) return
      if (e.key === "Escape" && !e.isComposing && w.draft.edit) {
        w.cancelEdit()
        return
      }
      if (e.key === "Escape" && w.running) {
        w.stop()
        return
      }
      if (!e.metaKey && !e.ctrlKey) return
      switch (e.key.toLowerCase()) {
        case "n":
          w.newChat()
          break
        case "o":
          w.addProject()
          break
        case "b":
          w.setSidebar(!w.sidebar)
          break
        case "k":
          w.setPanel({ type: "search" })
          break
        case ",":
          w.setPanel({ type: "settings" })
          break
        case "[":
          w.move(-1)
          break
        case "]":
          w.move(1)
          break
        default:
          return
      }
      e.preventDefault()
    }
    window.addEventListener("keydown", key)
    return () => window.removeEventListener("keydown", key)
  }, [w])
  return (
    <div className={"app" + (w.sidebar ? "" : " compact") + (desktop && macOS ? " macos" : " web")}>
      {w.sidebar && <Sidebar w={w} />}
      <main>
        <header data-tauri-drag-region>
          {!w.sidebar && <Navigation w={w} />}
          <button
            className="icon mobile-toggle"
            title="Toggle sidebar"
            onClick={() => w.setSidebar(!w.sidebar)}
          >
            <PanelLeft />
          </button>
          {w.chat && !w.chat.external ? (
            <ChatTitle key={w.chat.id} chat={w.chat} w={w} />
          ) : (
            <strong className="ellipsis" data-tauri-drag-region>
              {w.chat?.title || "New chat"}
            </strong>
          )}
          {w.chat && <ChatMenu w={w} chat={w.chat} />}
          <div className="header-actions">
            {w.updater.installed ? (
              <button className="header-button" onClick={w.updater.restart}>
                Restart to use {w.updater.installed}
              </button>
            ) : w.updater.busy && w.updater.status ? (
              <span className="update-status" role="status">{w.updater.status}</span>
            ) : null}
            {!w.sidebar && (
              <button className="icon" title={`New chat (${shortcut("N")})`} onClick={() => w.newChat()}>
                <SquarePen size={17} />
              </button>
            )}
            {w.id || w.project ? (
              <FolderActions w={w} />
            ) : (
              <button className="header-button" onClick={w.addProject} title={`Choose a trusted folder (${shortcut("O")})`}>
                <FolderPlus />
                Open project
              </button>
            )}
          </div>
        </header>
        {w.id ? <Conversation key={w.id} w={w} /> : <Welcome w={w} />}
      </main>
      {w.panel && <Panels w={w} />}
      {w.toast && !w.panel && (
        <div role="status" className="toast">
          {w.toast}
          <button className="icon" title="Dismiss" onClick={() => w.setToast("")}>
            <X size={15} />
          </button>
        </div>
      )}
      {w.dragging && (
        <div className="drop">
          <Paperclip />
          Drop to reference files
        </div>
      )}
    </div>
  )
}

createRoot(document.getElementById("root")!).render(<App />)
