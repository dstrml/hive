export type Tool = { kind: "tool"; text: string; detail: string }
export type Block = { kind: "text"; text: string } | Tool
export type BlockEvent =
  { kind: "delta"; text: string } | Tool | { kind: "toolUpdate"; index: number; detail: string }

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
