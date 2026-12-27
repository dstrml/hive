import type { Agent } from "./workspace"

export type Entry = {
  name: string
  description: string
  hint?: string
  kind: "command" | "skill" | "slashSkill"
}

const actions = {
  skills: "Browse skills for this agent",
  model: "Choose a model and reasoning effort",
  permissions: "Change the agent’s permissions",
  files: "Reference local files",
  new: "Start a new chat in this project",
  resume: "Search saved chats",
  settings: "Open Roost settings",
  stop: "Stop the current response",
}

export type Action = keyof typeof actions
export type Choice = Entry & { action?: Action }
export type Token = { prefix: "/" | "$"; start: number; end: number; query: string }

const codexCommands: Entry[] = [
  {
    name: "review",
    description: "Review uncommitted changes or give instructions",
    hint: "[instructions]",
    kind: "command",
  },
  { name: "compact", description: "Summarize the conversation to free up context", kind: "command" },
]

export function tokenAt(text: string, cursor: number): Token | null {
  const before = text.slice(0, cursor)
  const match = before.match(/(?:^|[\s([{>])([/$])([\p{L}\p{N}_:.-]*)$/u)
  if (!match) return null
  const prefix = match[1] as Token["prefix"]
  const query = match[2]
  const start = cursor - query.length - 1
  if (prefix === "/" && before.slice(0, start).trim()) return null
  if (prefix === "$" && /^\d/.test(query)) return null
  if (before.split("```").length % 2 === 0) return null
  const end = cursor + (text.slice(cursor).match(/^[\p{L}\p{N}_:.-]*/u)?.[0].length ?? 0)
  if (text[end] === "/") return null
  return { prefix, start, end, query }
}

export function choicesFor(agent: Agent, entries: Entry[], running: boolean): Choice[] {
  const commands = agent === "codex" ? codexCommands : entries.filter((e) => e.kind !== "skill")
  const skills = entries.filter((e) => e.kind === "skill")
  const local: Choice[] = []
  for (const action of Object.keys(actions) as Action[]) {
    if (action === "stop" && !running) continue
    let name: string = action
    while (commands.some((c) => c.name === name)) name = "app:" + name
    local.push({ action, name, description: actions[action], kind: "command" })
  }
  return [...commands, ...local, ...skills]
}

export function matchesFor(choices: Choice[], token: Token) {
  const query = token.query.toLowerCase()
  const matches = choices.filter((item) => {
    if (token.prefix === "$" && item.kind === "command") return false
    return item.name.toLowerCase().includes(query)
  })
  function rank(item: Choice) {
    const name = item.name.toLowerCase()
    if (name === query) return 0
    if (name.startsWith(query)) return 1
    return 2
  }
  return matches.sort((a, b) => rank(a) - rank(b))
}

export function choiceText(item: Choice, prefix: Token["prefix"]) {
  return (item.kind === "skill" ? "$" : prefix) + item.name
}

export function replaceToken(text: string, token: Token, replacement: string) {
  const tail = text.slice(token.end)
  const gap = replacement && replacement !== "$" && !/^[\s,;!?)\]}]/.test(tail) ? " " : ""
  const before = text.slice(0, token.start) + replacement + gap
  return {
    text: before + tail,
    cursor: before.length + (replacement && replacement !== "$" && tail.startsWith(" ") ? 1 : 0),
  }
}
