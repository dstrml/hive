import { expect, test } from "bun:test"
import { applyBlockEvent, type Block } from "../src/blocks"

test("late details update the intended search without splitting streamed text", () => {
  const search = { kind: "tool", text: "Search the web", detail: "" } as const
  let blocks: Block[] = []
  blocks = applyBlockEvent(blocks, search)
  blocks = applyBlockEvent(blocks, { kind: "delta", text: "Some " })
  blocks = applyBlockEvent(blocks, { kind: "delta", text: "text" })
  blocks = applyBlockEvent(blocks, search)
  blocks = applyBlockEvent(blocks, { kind: "toolUpdate", index: 2, detail: "two" })
  blocks = applyBlockEvent(blocks, { kind: "toolUpdate", index: 0, detail: "one" })
  expect(blocks).toEqual([
    { ...search, detail: "one" },
    { kind: "text", text: "Some text" },
    { ...search, detail: "two" },
  ])
  expect(applyBlockEvent(blocks, { kind: "toolUpdate", index: 0, detail: " " })).toBe(blocks)
  expect(applyBlockEvent(blocks, { kind: "toolUpdate", index: 1, detail: "wrong" })).toBe(blocks)
})
