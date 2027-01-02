import { useEffect, useRef, useState, type RefObject } from "react"
import { ChevronDown, ChevronUp, Search, X } from "lucide-react"
import { findMatches } from "./search"
import type { Workspace } from "./workspace"

type Props = {
  w: Workspace
  transcript: RefObject<HTMLDivElement | null>
  follow: RefObject<boolean>
}

function reveal(view: HTMLElement, range: Range) {
  const parent = range.startContainer.parentElement!
  const tool = parent.closest("details")
  if (tool) tool.open = true
  const block = parent.closest("pre, table")
  if (block) {
    const rect = range.getBoundingClientRect()
    const bounds = block.getBoundingClientRect()
    if (block.scrollWidth > block.clientWidth) block.scrollLeft += rect.left - bounds.left - block.clientWidth / 3
    if (block.scrollHeight > block.clientHeight) block.scrollTop += rect.top - bounds.top - block.clientHeight / 2
  }
  const rect = range.getBoundingClientRect()
  view.scrollTop += rect.top - view.getBoundingClientRect().top - (view.clientHeight - rect.height) / 2
}

export function ChatFind({ w, transcript, follow }: Props) {
  const { find, findInput } = w
  const [position, setPosition] = useState({ current: 0, total: 0, searching: false })
  const navigate = useRef<(step: number) => void>(() => {})
  useEffect(() => {
    const input = findInput.current!
    const root = transcript.current!
    const view = root.parentElement!
    if (!find) return
    input.value = find.query
    input.focus()
    let matches: Range[] = []
    let index = 0
    let target = find.turn
    let timer: number | undefined
    function show(scroll: boolean) {
      CSS.highlights?.delete("find-current")
      const range = matches[index]
      setPosition({ current: index + 1, total: matches.length, searching: !!input.value.trim() })
      if (!range) return
      if (scroll) {
        follow.current = false
        reveal(view, range)
      }
      if (CSS.highlights) CSS.highlights.set("find-current", new Highlight(range))
      else document.getSelection()?.setBaseAndExtent(range.startContainer, range.startOffset, range.endContainer, range.endOffset)
    }
    function search(reset: boolean) {
      const previous = matches.length
      if (!CSS.highlights && previous) document.getSelection()?.removeAllRanges()
      matches = findMatches(root, input.value.trim())
      if (CSS.highlights) {
        const highlight = new Highlight()
        for (const range of matches) highlight.add(range)
        CSS.highlights.set("find-match", highlight)
      }
      if (target) {
        index = matches.findIndex((r) => r.startContainer.parentElement?.closest("article")?.dataset.turn === target)
        if (index >= 0) target = undefined
      } else if (reset) index = 0
      index = Math.max(0, Math.min(matches.length - 1, index))
      show(reset || !previous)
    }
    navigate.current = (step) => {
      target = undefined
      if (!step) search(true)
      else if (matches.length) {
        index = (index + step + matches.length) % matches.length
        show(true)
      }
    }
    search(true)
    const observer = new MutationObserver(() => {
      if (timer !== undefined || !input.value.trim()) return
      timer = window.setTimeout(() => {
        timer = undefined
        search(false)
      }, 100)
    })
    observer.observe(root, { childList: true, characterData: true, subtree: true })
    return () => {
      window.clearTimeout(timer)
      observer.disconnect()
      if (!CSS.highlights && matches.length) document.getSelection()?.removeAllRanges()
      CSS.highlights?.delete("find-current")
      CSS.highlights?.delete("find-match")
    }
  }, [find, findInput, transcript, follow])
  const disabled = !position.total
  return (
    <div className="chat-find" role="search" aria-label="Find in chat">
      <Search size={15} />
      <input
        ref={findInput}
        placeholder="Find in chat"
        aria-label="Find in chat"
        onChange={() => navigate.current(0)}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing || event.key !== "Enter") return
          event.preventDefault()
          navigate.current(event.shiftKey ? -1 : 1)
        }}
      />
      <span role="status">
        {!w.turns ? "Loading…" : position.total ? `${position.current} of ${position.total}` : position.searching ? "No matches" : ""}
      </span>
      <button className="icon" disabled={disabled} title="Previous match (Shift+Enter)" onClick={() => navigate.current(-1)}>
        <ChevronUp />
      </button>
      <button className="icon" disabled={disabled} title="Next match (Enter)" onClick={() => navigate.current(1)}>
        <ChevronDown />
      </button>
      <button className="icon" title="Close search (Esc)" onClick={w.closeFind}>
        <X />
      </button>
    </div>
  )
}
