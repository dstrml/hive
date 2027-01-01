import { RefreshCw } from "lucide-react"
import type { ReactNode } from "react"
import { Menu } from "./controls"
import { agents, type Workspace } from "./workspace"

function percentage(value: number) {
  return value > 0 && value < 1 ? "<1%" : Math.round(value) + "%"
}

function UsageRing({ label, percent, children }: { label: string; percent?: number; children: ReactNode }) {
  const value = percent === undefined ? "Unavailable" : percentage(percent) + " used"
  const fill = Math.min(100, percent ?? 0)
  return (
    <Menu
      className="usage-ring"
      label={label + " · " + value}
      align="end"
      placement="above"
      trigger={
        <>
          <svg width="14" height="14" viewBox="0 0 16 16" fill="none" strokeWidth="2.25" aria-hidden="true">
            <circle cx="8" cy="8" r="6.75" stroke="currentColor" opacity=".18" />
            <circle cx="8" cy="8" r="6.75" stroke="currentColor" pathLength="100"
              strokeDasharray={fill + " 100"} transform="rotate(-90 8 8)" />
          </svg>
          {percent === undefined ? "–" : percentage(percent)}
        </>
      }
    >
      <div className="usage-details">
        <strong>{label}</strong>
        {percent !== undefined && <span>{value}</span>}
        {children}
      </div>
    </Menu>
  )
}

export function UsageRings({ w }: { w: Workspace }) {
  const { weekly, context, refresh, loading, failed } = w.usage
  const agent = agents[w.agent].name
  const contextPercent = context ? 100 * context.used / context.limit : w.id ? undefined : 0
  return (
    <div className="usage-rings" key={w.id ?? w.agent}>
      <UsageRing label="Weekly usage" percent={weekly?.percent}>
        {weekly ? (
          <>
            <p>{agent} · {percentage(Math.max(0, 100 - weekly.percent))} remaining</p>
            {weekly.resetsAt != null && (
              <p>Resets {new Date(weekly.resetsAt * 1000).toLocaleString(undefined, {
                weekday: "short", month: "short", day: "numeric", hour: "numeric", minute: "2-digit",
              })}</p>
            )}
            {failed && <p>Refresh failed. Showing the last reading.</p>}
          </>
        ) : (
          <p>{loading ? "Checking usage…" : failed ? "Couldn’t read usage from " + agent + "."
            : w.agent === "opencode" ? "OpenCode doesn’t report a weekly limit across providers."
            : agent + " hasn’t reported a weekly limit."}</p>
        )}
        {refresh && (
          <button data-keep disabled={loading} onClick={refresh}>
            <RefreshCw className={loading ? "spin" : ""} />
            {loading ? "Refreshing…" : "Refresh"}
          </button>
        )}
      </UsageRing>
      <UsageRing label="Context window" percent={contextPercent}>
        {context ? (
          <>
            <p>{context.used.toLocaleString()} of {context.limit.toLocaleString()} tokens</p>
            <p>{Math.max(0, context.limit - context.used).toLocaleString()} tokens remaining</p>
          </>
        ) : (
          <p>{w.id ? agent + " hasn’t reported a context size for this chat yet." :
            "Start a chat to see how many tokens are in use."}</p>
        )}
      </UsageRing>
    </div>
  )
}
