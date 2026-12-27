import { createRoot } from "react-dom/client"
import { useEffect } from "react"
import { invoke } from "@tauri-apps/api/core"
import { FolderOpen, FolderPlus, Paperclip, PanelLeft, SquarePen, X } from "lucide-react"
import { desktop, useWorkspace } from "./workspace"
import { macOS, openFolderLabel, shortcut } from "./platform"
import { Sidebar, Navigation, ChatMenu } from "./Sidebar"
import { Welcome } from "./Composer"
import { Conversation } from "./Conversation"
import { Panels } from "./Panels"
import "./styles.css"

function App() {
  const w = useWorkspace()
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (w.panel) return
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
          <strong className="ellipsis" data-tauri-drag-region>
            {w.chat?.title || "New chat"}
          </strong>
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
              <button
                className="header-button"
                title="Open working folder"
                onClick={() => invoke("open_folder", { project: w.project, chat: w.id || "" }).catch(w.error)}
              >
                <FolderOpen />
                {openFolderLabel}
              </button>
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
