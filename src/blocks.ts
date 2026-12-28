export type Tool = { kind: "tool"; text: string; detail: string }
type TextBlock = { kind: "text"; text: string }
export type Block = TextBlock | Tool
export type ToolGroup = { kind: "tool"; text: string; details: string[] }
export type BlockEvent =
  { kind: "delta"; text: string } | Tool | { kind: "toolUpdate"; index: number; detail: string }

const groupLabels = new Map([
  ["Search the web", "Searched the web"],
  ["WebSearch", "Searched the web"],
  ["Run command", "Ran commands"],
  ["Bash", "Ran commands"],
  ["Edit files", "Edited files"],
  ["Edit", "Edited files"],
  ["Read", "Read files"],
  ["Write", "Wrote files"],
])

export function toolLabel(group: ToolGroup) {
  return group.details.length > 1 ? groupLabels.get(group.text) ?? group.text : group.text
}

export function groupToolSteps(blocks: Block[]) {
  const groups: (TextBlock | ToolGroup)[] = []
  for (const block of blocks) {
    if (block.kind === "text") {
      if (block.text.trim()) groups.push(block)
      continue
    }
    const last = groups.at(-1)
    if (last?.kind === "tool" && last.text === block.text) last.details.push(block.detail)
    else groups.push({ kind: "tool", text: block.text, details: [block.detail] })
  }
  return groups
}

export function applyBlockEvent(blocks: Block[], event: BlockEvent): Block[] {
  if (event.kind === "tool") return [...blocks, event]
  if (event.kind === "toolUpdate") {
    const tool = blocks[event.index]
    if (tool?.kind !== "tool" || !event.detail.trim()) return blocks
    const updated = blocks.slice()
    updated[event.index] = { ...tool, detail: event.detail }
    return updated
  }
  const last = blocks.at(-1)
  if (last?.kind === "text") {
    return [...blocks.slice(0, -1), { kind: "text", text: last.text + event.text }]
  }
  return [...blocks, { kind: "text", text: event.text }]
}
