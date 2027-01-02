import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react"
import Markdown from "react-markdown"
import remarkGfm from "remark-gfm"
import {
  ArrowDown,
  ChevronLeft,
  ChevronRight,
  CircleAlert,
  File,
  LoaderCircle,
  Pencil,
  RotateCcw,
  SquareTerminal,
} from "lucide-react"
import { invoke } from "@tauri-apps/api/core"
import { fileName, type Turn, type Workspace } from "./workspace"
import { CopyButton } from "./controls"
import { Composer } from "./Composer"
import { ChatFind } from "./ChatFind"
import { RunIndicator } from "./RunIndicator"
import { ImageInLink, InlineImage, imageSource, localImageSource } from "./InlineImage"
import { linkSource, localFilePath } from "./links"
import { revealFileLabel } from "./platform"
import { badgeLabel } from "./badges"
import { groupVersions } from "./edits"
import { groupToolSteps, toolLabel, type ToolGroup } from "./blocks"

function Code({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLPreElement>(null)
  const [content, setContent] = useState("")
  useLayoutEffect(() => setContent(ref.current?.textContent || ""), [children])
  return (
    <div className="code">
      <pre ref={ref}>{children}</pre>
      <CopyButton value={content} />
    </div>
  )
}

type RichTextProps = { text: string; turn: string; error: Workspace["error"] }

const RichText = memo(function RichText({ text, turn, error }: RichTextProps) {
  return (
    <div className="markdown" data-message-text>
      <Markdown
        remarkPlugins={[remarkGfm]}
        urlTransform={(url, key) => (key === "src" ? imageSource(url, turn) : linkSource(url))}
        components={{
          pre: ({ children }) => <Code>{children}</Code>,
          img: InlineImage,
          a: ({ href = "", children, title }) => {
            const web = /^https?:\/\//i.test(href)
            const path = web ? undefined : localFilePath(href)
            if (!web && !path) return <span>{children}</span>
            return (
              <a
                href={web ? href : "#"}
                title={path ? revealFileLabel + " · " + path : title}
                onClick={(e) => {
                  e.preventDefault()
                  if (path) invoke("reveal_chat_file", { turn, path }).catch(error)
                  else invoke("open_link", { url: href }).catch(error)
                }}
              >
                <ImageInLink.Provider value={true}>{children}</ImageInLink.Provider>
              </a>
            )
          },
        }}
      >
        {text}
      </Markdown>
    </div>
  )
})

const Prompt = memo(function Prompt({ prompt, badges }: Pick<Turn, "prompt" | "badges">) {
  const parts: ReactNode[] = []
  let cursor = 0
  for (const { from, to, kind } of badges) {
    if (from < cursor || to <= from || to > prompt.length) continue
    const value = prompt.slice(from, to)
    parts.push(
      prompt.slice(cursor, from),
      <span key={from} className={"prompt-badge " + kind} title={value}>
        <span className="ellipsis">{badgeLabel(value)}</span>
      </span>,
    )
    cursor = to
  }
  return (
    <div className="bubble" data-message-text>
      {parts}
      {prompt.slice(cursor)}
    </div>
  )
})

function ToolStep({ tool }: { tool: ToolGroup }) {
  const label = (
    <>
      <SquareTerminal size={15} />
      <span className="ellipsis">{toolLabel(tool)}</span>
    </>
  )
  if (!tool.details.some((detail) => detail.trim())) return <div className="tool tool-label">{label}</div>
  return (
    <details className="tool">
      <summary className="tool-label">
        {label}
        <ChevronRight size={14} />
      </summary>
      {tool.details.map((detail, i) => detail.trim() && <pre key={i} data-message-text>{detail}</pre>)}
    </details>
  )
}

function Message({ versions, w }: { versions: Turn[]; w: Workspace }) {
  const target = versions.findIndex((version) => version.id === w.find?.turn)
  const [index, setIndex] = useState(target >= 0 ? target : versions.length - 1)
  useLayoutEffect(() => {
    if (target >= 0) setIndex(target)
  }, [target, w.find])
  const turn = versions[index]
  const active = w.running?.id === turn.id ? w.running : undefined
  const blocks = useMemo(() => groupToolSteps(turn.blocks), [turn.blocks])
  const response = blocks
    .filter((b) => b.kind === "text")
    .map((b) => b.text)
    .join("\n")
  return (
    <article className="turn" data-turn={turn.id} key={turn.id}>
      <div className="user">
        {!!turn.files.length && (
          <div className="files">
            {turn.files.map((path) =>
              !active?.starting && /\.(?:png|jpe?g|gif|webp|avif|bmp|svg|tiff?|ico)$/i.test(path) ? (
                <InlineImage
                  key={path}
                  src={localImageSource(path, turn.id)}
                  alt={fileName(path)}
                  title={path}
                />
              ) : (
                <span className="chip" key={path} title={path}>
                  <File size={13} />
                  {fileName(path)}
                </span>
              ),
            )}
          </div>
        )}
        <Prompt prompt={turn.prompt} badges={turn.badges} />
        <div className="message-tools">
          {versions.length > 1 && (
            <div className="versions">
              <button
                className="icon"
                title="Previous version"
                disabled={index === 0}
                onClick={() => setIndex(index - 1)}
              >
                <ChevronLeft size={14} />
              </button>
              <span aria-live="polite">{index + 1} / {versions.length}</span>
              <button
                className="icon"
                title="Next version"
                disabled={index === versions.length - 1}
                onClick={() => setIndex(index + 1)}
              >
                <ChevronRight size={14} />
              </button>
            </div>
          )}
          {turn.id === w.editableTurn?.id && (
            <button
              className="icon"
              title="Stop and edit message"
              aria-label="Stop and edit message"
              onClick={w.editLast}
            >
              <Pencil size={14} />
            </button>
          )}
          <CopyButton value={turn.prompt} />
        </div>
      </div>
      <div className="response">
        {blocks.map((block, i) =>
          block.kind === "text" ? (
            <RichText key={i} text={block.text} turn={turn.id} error={w.error} />
          ) : (
            <ToolStep key={i} tool={block} />
          ),
        )}
        {active && <RunIndicator run={active} />}
        {turn.stopped && <span className="status">Stopped</span>}
        {turn.error && (
          <div className="turn-error" data-message-text>
            <CircleAlert size={16} />
            <span>{turn.error}</span>
          </div>
        )}
        {!active && (
          <div className="reply-tools">
            {!!response && <CopyButton value={response.trim()} />}
            {(turn.error || turn.stopped) && !w.running && !w.draft.edit && index === versions.length - 1 && (
              <button onClick={() => w.send(turn.prompt, turn.files, turn.badges)}>
                <RotateCcw size={13} />
                Retry
              </button>
            )}
          </div>
        )}
      </div>
    </article>
  )
}

export function Conversation({ w }: { w: Workspace }) {
  const messages = useMemo(() => groupVersions(w.turns ?? []), [w.turns])
  const ref = useRef<HTMLDivElement>(null)
  const transcript = useRef<HTMLDivElement>(null)
  const follow = useRef(true)
  const [away, setAway] = useState(false)
  const updateFollow = useCallback((view: HTMLDivElement, threshold: number) => {
    follow.current = view.scrollHeight - view.scrollTop - view.clientHeight <= threshold
    setAway(!follow.current)
  }, [])
  function scroll() {
    if (ref.current) ref.current.scrollTop = ref.current.scrollHeight
  }
  useLayoutEffect(() => {
    if (follow.current) scroll()
  }, [w.turns, w.running?.approval])
  useEffect(() => {
    const view = ref.current!
    const content = transcript.current!
    const disclosures = new MutationObserver(() => updateFollow(view, 1))
    disclosures.observe(content, { subtree: true, attributeFilter: ["open"] })
    const observer = new ResizeObserver(() => {
      if (follow.current) scroll()
    })
    observer.observe(view)
    observer.observe(content)
    return () => {
      disclosures.disconnect()
      observer.disconnect()
    }
  }, [updateFollow])
  return (
    <>
      {w.find && <ChatFind w={w} transcript={transcript} follow={follow} />}
      <div
        className="messages"
        ref={ref}
        onScroll={(e) => updateFollow(e.currentTarget, follow.current ? 72 : 1)}
      >
        <div className="transcript" ref={transcript}>
          {!w.turns &&
            (w.historyError ? (
              <div className="history-state">
                <CircleAlert size={17} />
                {w.historyError}
                <button className="secondary" onClick={w.retryHistory}>
                  Retry
                </button>
              </div>
            ) : (
              <div className="history-state" role="status">
                <LoaderCircle size={16} className="spin" />
                Loading conversation…
              </div>
            ))}
          {messages.map((versions) => (
            <Message key={versions.at(-1)!.id} versions={versions} w={w} />
          ))}
        </div>
      </div>
      <div className="dock">
        {away && (
          <button title="Scroll to latest" className="icon jump" onClick={scroll}>
            <ArrowDown size={17} />
          </button>
        )}
        <Composer w={w} />
      </div>
    </>
  )
}
