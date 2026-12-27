import { expect, test } from "bun:test"
import { EditorState } from "@codemirror/state"
import { history, undo } from "@codemirror/commands"
import { badgeExtension, editorBadges } from "../src/badges"
import { insertSpeech } from "../src/speech"

test("dictation keeps the current command and places the caret after the transcript", () => {
  const badges = [{ from: 0, to: 7, kind: "command" as const }]
  const state = EditorState.create({
    doc: "/review",
    selection: { anchor: 7 },
    extensions: [badgeExtension(badges)],
  })
  const next = insertSpeech(state, "  the new tests  ")!.state
  expect(next.doc.toString()).toBe("/review the new tests ")
  expect(editorBadges(next)).toEqual(badges)
  expect(next.selection.main.head).toBe(next.doc.length)
})

test("dictation replaces only selected text in one undo step", () => {
  const state = EditorState.create({
    doc: "Fix this, please.",
    selection: { anchor: 4, head: 8 },
    extensions: [history()],
  })
  const next = insertSpeech(state, "the bug")!.state
  expect(next.doc.toString()).toBe("Fix the bug, please.")
  expect(
    undo({ state: next, dispatch: (change) => expect(change.newDoc.toString()).toBe(state.doc.toString()) }),
  ).toBe(true)
})

test("blank transcripts do not change drafts and newlines are preserved", () => {
  const state = EditorState.create({ doc: "Next:\n", selection: { anchor: 6 } })
  expect(insertSpeech(state, "  ")).toBeNull()
  expect(insertSpeech(state, "Check the logs.")!.newDoc.toString()).toBe("Next:\nCheck the logs. ")
})
