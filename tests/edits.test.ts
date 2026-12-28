import { expect, test } from "bun:test"
import { editDraft, groupVersions } from "../src/edits"
import type { Turn } from "../src/workspace"

const original: Turn = {
  id: "first",
  prompt: "/fix $docs",
  badges: [{ from: 0, to: 4, kind: "command" }, { from: 5, to: 10, kind: "skill" }],
  files: ["/tmp/example.png"],
  replaces: null,
  blocks: [{ kind: "text", text: "Partial reply" }],
  stopped: true,
  error: null,
}

test("editing restores the prompt and keeps the follow-up draft separate", () => {
  const previous = { text: "Follow-up", badges: [], files: ["/tmp/other.txt"] }
  const draft = editDraft(original, previous)
  expect(draft.text).toBe(original.prompt)
  expect(draft.badges).toEqual(original.badges)
  expect(draft.files).toEqual(original.files)
  expect(draft.edit?.id).toBe(original.id)
  draft.text = "Changed"
  draft.files = []
  expect(draft.edit?.previous).toEqual(previous)
  expect(original.prompt).toBe("/fix $docs")
  expect(original.files).toHaveLength(1)
})

test("successive edits share one message while follow-ups stay separate", () => {
  const second = { ...original, id: "second", replaces: original.id }
  const third = { ...original, id: "third", replaces: second.id }
  const next = { ...original, id: "next" }
  expect(groupVersions([original, second, third, next])).toEqual([[original, second, third], [next]])
  expect(groupVersions([original, next, second])).toEqual([[original], [next], [second]])
})
