import { memo, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react"
import Markdown, { defaultUrlTransform } from "react-markdown"
import remarkGfm from "remark-gfm"
import { ArrowDown, ChevronRight, CircleAlert, File, RotateCcw, SquareTerminal } from "lucide-react"
import { invoke } from "@tauri-apps/api/core"
import { fileName, type Turn, type Workspace } from "./workspace"
import { CopyButton } from "./controls"
import { Composer } from "./Composer"
import { RunIndicator } from "./RunIndicator"
import { ImageInLink, InlineImage, imageSource, localImageSource } from "./InlineImage"
import { badgeLabel } from "./badges"
import type { Tool } from "./blocks"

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
    <div className="markdown">
      <Markdown
        remarkPlugins={[remarkGfm]}
        urlTransform={(url, key) => (key === "src" ? imageSource(url, turn) : defaultUrlTransform(url))}
        components={{
          pre: ({ children }) => <Code>{children}</Code>,
          img: InlineImage,
          a: ({ href, children }) =>
            href && /^https?:\/\//i.test(href) ? (
              <a
                href={href}
                onClick={(e) => {
                  e.preventDefault()
                  invoke("open_link", { url: href }).catch(error)
                }}
              >
                <ImageInLink.Provider value={true}>{children}</ImageInLink.Provider>
              </a>
            ) : (
              <span>{children}</span>
            ),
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
    <div className="bubble">
      {parts}
      {prompt.slice(cursor)}
    </div>
  )
})

function ToolStep({ tool }: { tool: Tool }) {
  const label = (
    <>
      <SquareTerminal size={15} />
      <span className="ellipsis">{tool.text}</span>
    </>
  )
  if (!tool.detail.trim()) return <div className="tool tool-label">{label}</div>
  return (
    <details className="tool">
      <summary className="tool-label">
        {label}
        <ChevronRight size={14} />
      </summary>
      <pre>{tool.detail}</pre>
    </details>
  )
}

function Message({ turn, w }: { turn: Turn; w: Workspace }) {
  const active = w.running?.id === turn.id ? w.running : undefined
  const response = turn.blocks
    .filter((b) => b.kind === "text")
    .map((b) => b.text)
    .join("\n")
  return (
    <article className="turn">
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
        <CopyButton value={turn.prompt} />
      </div>
      <div className="response">
        {turn.blocks.map((block, i) =>
          block.kind === "text" ? (
            <RichText key={i} text={block.text} turn={turn.id} error={w.error} />
          ) : (
            <ToolStep key={i} tool={block} />
          ),
        )}
        {active && <RunIndicator run={active} />}
        {turn.stopped && <span className="status">Stopped</span>}
        {turn.error && (
          <div className="turn-error">
            <CircleAlert size={16} />
            <span>{turn.error}</span>
          </div>
        )}
        {!active && (
          <div className="reply-tools">
            {!!response && <CopyButton value={response.trim()} />}
            {(turn.error || turn.stopped) && !w.running && (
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
  const ref = useRef<HTMLDivElement>(null)
  const transcript = useRef<HTMLDivElement>(null)
  const follow = useRef(true)
  const [away, setAway] = useState(false)
  function scroll() {
    if (ref.current) ref.current.scrollTop = ref.current.scrollHeight
  }
  useLayoutEffect(() => {
    if (follow.current) scroll()
  }, [w.turns, w.running?.approval])
  useEffect(() => {
    const observer = new ResizeObserver(() => {
      if (follow.current) scroll()
    })
    observer.observe(ref.current!)
    observer.observe(transcript.current!)
    return () => observer.disconnect()
  }, [])
  return (
    <>
      <div
        className="messages"
        ref={ref}
        onScroll={(e) => {
          const view = e.currentTarget
          follow.current = view.scrollHeight - view.scrollTop - view.clientHeight < 72
          setAway(!follow.current)
        }}
      >
        <div className="transcript" ref={transcript}>
          {w.turns?.map((turn) => (
            <Message key={turn.id} turn={turn} w={w} />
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
