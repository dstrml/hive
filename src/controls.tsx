import { useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react"
import { createPortal } from "react-dom"
import { Check, Copy, FolderOpen, SquareTerminal } from "lucide-react"
import { invoke } from "@tauri-apps/api/core"
import { agents, desktop, type Agent, type Workspace } from "./workspace"
import { openFolderLabel, openTerminalLabel } from "./platform"

export function FolderActions({ w, path }: { w: Workspace; path?: string }) {
  const target = path ? { project: path, chat: "" } : { project: w.project, chat: w.id ?? "" }
  const className = path ? undefined : "header-button folder-action"
  return (
    <>
      <button
        className={className}
        title={openFolderLabel}
        aria-label={openFolderLabel}
        onClick={() => invoke("open_folder", target).catch(w.error)}
      >
        <FolderOpen />
        {path && openFolderLabel}
      </button>
      <button
        className={className}
        title={openTerminalLabel}
        aria-label={openTerminalLabel}
        onClick={() => invoke("open_terminal", target).catch(w.error)}
      >
        <SquareTerminal />
        {path && openTerminalLabel}
      </button>
    </>
  )
}

export function Logo({ agent, size = 18 }: { agent: Agent; size?: number }) {
  return (
    <img
      alt=""
      className={"logo " + agent}
      src={agents[agent].icon}
      width={size}
      height={size}
      draggable={false}
    />
  )
}

type MenuProps = {
  label: string
  trigger: ReactNode
  children: ReactNode
  className?: string
  align?: "start" | "end"
  disabled?: boolean
  onPress?: () => void
  buttonRef?: RefObject<HTMLButtonElement | null>
  placement?: "above" | "below"
}

export function Menu({
  label,
  trigger,
  children,
  className,
  disabled,
  onPress,
  buttonRef,
  align = "start",
  placement = "below",
}: MenuProps) {
  const [open, setOpen] = useState(false)
  const localButton = useRef<HTMLButtonElement>(null)
  const button = buttonRef ?? localButton
  const popup = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const element = popup.current
    if (!open || !element || !button.current) return
    const rect = button.current.getBoundingClientRect()
    const { width, height } = element.getBoundingClientRect()
    const above = rect.top - 12
    const below = innerHeight - rect.bottom - 12
    const up = placement === "above" ? above >= height || above > below : below < height && below < above
    const left = align === "start" ? rect.left : rect.right - width
    element.style.maxHeight = Math.max(0, up ? above : below) + "px"
    element.style.left = Math.max(8, Math.min(left, innerWidth - width - 8)) + "px"
    if (up) element.style.bottom = innerHeight - rect.top + 5 + "px"
    else element.style.top = rect.bottom + 5 + "px"
    const close = () => setOpen(false)
    const click = (e: Event) => {
      if (!button.current?.contains(e.target as Node) && !element.contains(e.target as Node)) close()
    }
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation()
        close()
        button.current?.focus()
      }
      if (["ArrowDown", "ArrowUp"].includes(e.key)) {
        if (e.target instanceof HTMLInputElement && e.target.type === "range") return
        const items = Array.from(element.querySelectorAll<HTMLElement>("button:enabled, input[type=range]"))
        if (!items.length) return
        e.preventDefault()
        const index = items.indexOf(document.activeElement as HTMLElement)
        items[(index + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length].focus()
      }
    }
    window.addEventListener("pointerdown", click, true)
    window.addEventListener("resize", close)
    window.addEventListener("keydown", key, true)
    document.addEventListener("focusin", click)
    return () => {
      window.removeEventListener("pointerdown", click, true)
      window.removeEventListener("resize", close)
      window.removeEventListener("keydown", key, true)
      document.removeEventListener("focusin", click)
    }
  }, [open, align, placement, button])
  return (
    <>
      <button
        ref={button}
        type="button"
        title={label}
        aria-label={label}
        aria-expanded={open}
        disabled={disabled}
        className={className}
        onClick={() => {
          if (onPress && !open) onPress()
          else setOpen((v) => !v)
        }}
        onContextMenu={
          onPress
            ? (event) => {
                event.preventDefault()
                setOpen(true)
              }
            : undefined
        }
      >
        {trigger}
      </button>
      {open &&
        createPortal(
          <div
            ref={popup}
            role="group"
            aria-label={label}
            className="popup"
            onClick={(e) => {
              if ((e.target as HTMLElement).closest("button:not([data-keep])")) setOpen(false)
            }}
          >
            {children}
          </div>,
          document.body,
        )}
    </>
  )
}

export function CopyButton({ value }: { value: string }) {
  const [copied, setCopied] = useState(false)
  async function copy() {
    if (desktop) await invoke("copy_text", { text: value })
    else await navigator.clipboard.writeText(value)
    setCopied(true)
    setTimeout(() => setCopied(false), 1500)
  }
  return (
    <button className="icon copy" title={copied ? "Copied" : "Copy"} onClick={copy}>
      {copied ? <Check size={14} /> : <Copy size={14} />}
    </button>
  )
}
