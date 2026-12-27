import { memo, useEffect, useState } from "react"
import { CircleStop, MessageCircleQuestion } from "lucide-react"
import type { Running } from "./workspace"

const verbs = [
  "Thinking", "Brewing", "Untangling", "Musing", "Sketching", "Sifting", "Pondering",
  "Tinkering", "Weaving", "Percolating", "Noodling", "Distilling", "Plotting", "Composing",
  "Puzzling", "Scheming", "Riffing", "Reckoning", "Marinating", "Conjuring", "Combobulating",
]

function elapsedLabel(seconds: number) {
  if (seconds < 60) return `${seconds}s`
  const minutes = Math.floor(seconds / 60)
  if (minutes < 60) return `${minutes}m ${seconds % 60}s`
  const hours = Math.floor(minutes / 60)
  if (hours < 24) return `${hours}h ${minutes % 60}m`
  return `${Math.floor(hours / 24)}d ${hours % 24}h`
}

function Progress({ run }: { run: Running }) {
  const [seconds, setSeconds] = useState(() => Math.floor((performance.now() - run.startedAt) / 1000))
  useEffect(() => {
    const timer = setInterval(() => setSeconds(Math.floor((performance.now() - run.startedAt) / 1000)), 1000)
    return () => clearInterval(timer)
  }, [run.startedAt])

  const start = parseInt(run.id.slice(0, 8), 16)
  const verb = verbs[(start + Math.floor(seconds / 7)) % verbs.length]
  return (
    <>
      <svg className="run-layers" width="18" height="18" viewBox="0 0 20 20" aria-hidden="true">
        <path d="M2 13.5 10 17.5 18 13.5" />
        <path d="M2 9.5 10 13.5 18 9.5" />
        <path d="M2 5.5 10 1.5 18 5.5 10 9.5Z" />
      </svg>
      <span className="run-verb" key={verb} aria-hidden="true">{verb}…</span>
      <span className="run-time" aria-hidden="true">{elapsedLabel(seconds)}</span>
    </>
  )
}

export const RunIndicator = memo(function RunIndicator({ run }: { run: Running }) {
  const status = run.stopping ? "Stopping" : run.approval ? "Waiting for you" : null
  return (
    <div className="run-indicator" role="status" aria-label={status ?? "Agent is responding"}>
      {status ? (
        <>
          {run.stopping ? <CircleStop size={16} /> : <MessageCircleQuestion size={16} className="attention" />}
          {status}
        </>
      ) : (
        <Progress run={run} />
      )}
    </div>
  )
})
