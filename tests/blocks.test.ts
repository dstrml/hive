import { expect, test } from "bun:test"
import { applyBlockEvent, groupToolSteps, toolLabel, type Block } from "../src/blocks"

test("consecutive searches keep their order and repeated queries as details stream in", () => {
  const search = { kind: "tool", text: "Search the web", detail: "" } as const
  let blocks: Block[] = [search, search, search]
  blocks = applyBlockEvent(blocks, { kind: "toolUpdate", index: 2, detail: "one" })
  blocks = applyBlockEvent(blocks, { kind: "toolUpdate", index: 1, detail: "two\nthree" })
  expect(groupToolSteps(blocks)).toEqual([
    { kind: "tool", text: search.text, details: ["", "two\nthree", "one"] },
  ])
  blocks = applyBlockEvent(blocks, { kind: "toolUpdate", index: 0, detail: "one" })
  const groups = groupToolSteps(blocks)
  expect(groups).toHaveLength(1)
  const group = groups[0]
  if (group.kind !== "tool") throw new Error("Expected a search group")
  expect(toolLabel(group)).toBe("Searched the web")
  expect(group.details).toEqual(["one", "two\nthree", "one"])
  expect(blocks).toHaveLength(3)
})

test("text and different tools separate groups, including custom tools", () => {
  const step = { kind: "tool", text: "Inspect project", detail: "a" } as const
  const command = { kind: "tool", text: "Run command", detail: "pwd" } as const
  const text = { kind: "text", text: "Next" } as const
  const groups = groupToolSteps([step, { kind: "text", text: "\n" }, step, command, step, text, step])
  expect(groups).toEqual([
    { kind: "tool", text: step.text, details: ["a", "a"] },
    { kind: "tool", text: command.text, details: ["pwd"] },
    { kind: "tool", text: step.text, details: ["a"] },
    text,
    { kind: "tool", text: step.text, details: ["a"] },
  ])
})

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
