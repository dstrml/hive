import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react"
import { Channel, invoke } from "@tauri-apps/api/core"
import { Check, LoaderCircle, Mic, Square } from "lucide-react"
import { desktop, type Workspace } from "./workspace"
import { macOS } from "./platform"
import { holdDelay, insertSpeech, levelCount } from "./speech"
import { Menu } from "./controls"

type Device = { id: string; name: string }
type Update =
  | { kind: "listening"; level: number; seconds: number }
  | { kind: "transcribing" }
  | { kind: "downloading"; progress: number }
type Status = Update | { kind: "starting" }
type Session = { id: string; stopping: boolean; setup: boolean }

function Microphones() {
  const [devices, setDevices] = useState<Device[]>()
  const [error, setError] = useState("")
  useEffect(() => {
    invoke<Device[]>("microphones")
      .then(setDevices)
      .catch((e) => setError(String(e)))
  }, [])
  const selected = localStorage.getItem("microphone")
  const current = devices?.some((d) => d.id === selected) ? selected : null
  return (
    <>
      <span className="menu-title">Microphone</span>
      <button onClick={() => localStorage.removeItem("microphone")}>
        System default{!current && <Check className="end" />}
      </button>
      {devices?.map((d) => (
        <button key={d.id} onClick={() => localStorage.setItem("microphone", d.id)}>
          <span className="ellipsis">{d.name}</span>
          {current === d.id && <Check className="end" />}
        </button>
      ))}
      {error && <p className="menu-note">{error}</p>}
      {!devices && !error && <span className="menu-title">Finding microphones…</span>}
    </>
  )
}

function VoiceTrack({ status, levels }: { status: Status; levels: number[] }) {
  if (status.kind !== "listening") {
    return (
      <span className="voice-track" role="status">
        {status.kind === "downloading"
          ? `Downloading speech model · ${Math.round(status.progress * 100)}%`
          : status.kind === "starting"
            ? "Starting microphone…"
            : "Transcribing…"}
      </span>
    )
  }
  return (
    <div className="voice-track" role="status" aria-label="Recording">
      <span className="wave" aria-hidden="true">
        {levels.map((level, i) => (
          <i key={i} style={{ height: 3 + level * 14, opacity: 0.35 + level * 0.65 }} />
        ))}
      </span>
      <span className={status.seconds >= 50 ? "voice-time attention" : "voice-time"}>
        0:{String(status.seconds).padStart(2, "0")}
      </span>
    </div>
  )
}

export function useDictation(w: Workspace) {
  const { input, id, project, agent, panel, error, setToast } = w
  const [ready, setReady] = useState<boolean>()
  const [status, setStatus] = useState<Status | null>(null)
  const [levels, setLevels] = useState<number[]>([])
  const session = useRef<Session | null>(null)
  const pressed = useRef<number | null>(null)

  useEffect(() => {
    if (!desktop || !macOS) return
    const check = () => {
      if (session.current) return
      invoke<boolean>("dictation_ready")
        .then((installed) => {
          if (!session.current) setReady(installed)
        })
        .catch(() => setReady(undefined))
    }
    check()
    window.addEventListener("focus", check)
    return () => window.removeEventListener("focus", check)
  }, [])

  const stop = useCallback(
    (cancel: boolean) => {
      const current = session.current
      if (!current || (!cancel && (current.stopping || current.setup))) return
      current.stopping = true
      if (cancel) {
        session.current = null
        pressed.current = null
        setStatus(null)
      } else {
        setStatus({ kind: "transcribing" })
      }
      invoke("dictation_stop", { id: current.id, cancel }).catch(error)
    },
    [error],
  )

  const toggle = useCallback(async () => {
    if (session.current) {
      stop(false)
      return
    }
    const editor = input.current
    if (!editor || ready === undefined || panel) return
    editor.focus()
    const current = { id: crypto.randomUUID(), stopping: false, setup: !ready }
    session.current = current
    setLevels(Array(levelCount).fill(0))
    setStatus(current.setup ? { kind: "downloading", progress: 0 } : { kind: "starting" })
    const events = new Channel<Update | { kind: "started" }>()
    events.onmessage = (update) => {
      if (update.kind === "started") {
        if (current.stopping) {
          invoke("dictation_stop", { id: current.id, cancel: session.current !== current }).catch(error)
        }
        return
      }
      if (session.current !== current || current.stopping) return
      if (update.kind === "listening") setLevels((old) => [...old.slice(1), update.level])
      if (update.kind === "transcribing") current.stopping = true
      setStatus(update)
    }
    try {
      const text = await invoke<string>("dictate", {
        id: current.id,
        device: localStorage.getItem("microphone"),
        setup: current.setup,
        events,
      })
      if (session.current !== current || editor !== input.current) return
      if (current.setup) {
        setReady(true)
        setToast("Dictation is ready. Press ⌘D to record.")
        return
      }
      const change = insertSpeech(editor.state, text)
      if (change) editor.dispatch(change)
      editor.focus()
    } catch (reason) {
      if (session.current === current) {
        error(reason)
        invoke<boolean>("dictation_ready").then(setReady).catch(error)
      }
    } finally {
      if (session.current === current) {
        session.current = null
        pressed.current = null
        setStatus(null)
      }
    }
  }, [ready, panel, input, stop, error, setToast])

  useLayoutEffect(() => {
    const cancel = () => stop(true)
    window.addEventListener("pagehide", cancel)
    return () => {
      window.removeEventListener("pagehide", cancel)
      cancel()
    }
  }, [id, project, agent, panel, stop, w.draft.edit?.id])

  useEffect(() => {
    if (ready === undefined || panel) return
    const keyDown = (event: KeyboardEvent) => {
      if (event.isComposing || document.querySelector("dialog[open]")) return
      if (event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey && event.code === "KeyD") {
        event.preventDefault()
        event.stopPropagation()
        if (event.repeat) return
        pressed.current = session.current ? null : performance.now()
        void toggle()
      } else if (
        session.current &&
        (event.key === "Escape" || (event.key === "Enter" && !event.shiftKey && input.current?.hasFocus))
      ) {
        event.preventDefault()
        event.stopPropagation()
        stop(event.key === "Escape")
      }
    }
    const release = () => {
      if (pressed.current !== null && performance.now() - pressed.current >= holdDelay) stop(false)
      pressed.current = null
    }
    const keyUp = (event: KeyboardEvent) => {
      if (event.code === "KeyD" || event.key === "Meta") release()
    }
    window.addEventListener("keydown", keyDown, true)
    window.addEventListener("keyup", keyUp, true)
    window.addEventListener("blur", release)
    return () => {
      window.removeEventListener("keydown", keyDown, true)
      window.removeEventListener("keyup", keyUp, true)
      window.removeEventListener("blur", release)
    }
  }, [input, ready, panel, toggle, stop])

  const action = ready
    ? "Dictate (⌘D). Right-click to choose a microphone."
    : "Set up voice dictation (⌘D). One-time download of about 700 MB."
  const busy = status && status.kind !== "listening"
  return {
    active: !!status,
    cancel: () => stop(true),
    controls: ready !== undefined && (
      <>
        {status && <VoiceTrack status={status} levels={levels} />}
        {status ? (
          <button
            type="button"
            className="icon voice-stop"
            disabled={!!busy}
            onClick={() => stop(false)}
            aria-label={busy ? "Preparing dictation" : "Stop and transcribe"}
            title={busy ? undefined : "Stop and transcribe (⌘D)"}
          >
            {busy ? <LoaderCircle size={16} className="spin" /> : <Square fill="currentColor" size={11} />}
          </button>
        ) : (
          <Menu
            label={action}
            className="icon dictate"
            trigger={<Mic size={18} />}
            align="end"
            placement="above"
            onPress={() => void toggle()}
          >
            <Microphones />
          </Menu>
        )}
      </>
    ),
  }
}
