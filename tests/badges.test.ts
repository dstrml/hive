import { expect, test } from "bun:test"
import { history, redo, undo } from "@codemirror/commands"
import { EditorState, type Transaction } from "@codemirror/state"
import {
  backspaceBadge,
  badgeExtension,
  badgeLabel,
  complete,
  editorBadges,
  editorToken,
  trimPrompt,
  type Badge,
} from "../src/badges"
import { choiceText, type Choice } from "../src/completions"

function editor(doc: string, badges: Badge[] = []) {
  return EditorState.create({
    doc,
    selection: { anchor: doc.length },
    extensions: [badgeExtension(badges), history()],
  })
}

function pick(state: EditorState, choice: Choice) {
  const token = editorToken(state)!
  return state.update(complete(state, token, choiceText(choice, token.prefix), choice)).state
}

const review: Choice = { name: "review", kind: "command", description: "" }
const skill: Choice = { name: "design:audit-ui", kind: "skill", description: "" }

test("commands and skills keep the CLI text and only mark selected ranges", () => {
  let state = pick(editor("/re"), review)
  expect(state.doc.toString()).toBe("/review ")
  expect(editorBadges(state)).toEqual([{ from: 0, to: 7, kind: "command" }])
  state = state.update(state.replaceSelection("📝 use $des")).state
  state = pick(state, skill)
  const text = state.doc.toString()
  expect(text).toBe("/review 📝 use $design:audit-ui ")
  expect(state.selection.main.head).toBe(text.length)
  const badges = editorBadges(state)
  expect(badges).toHaveLength(2)
  const { from, to } = badges[1]
  expect(state.sliceDoc(from, to)).toBe("$design:audit-ui")
  expect(badgeLabel(state.sliceDoc(from, to))).toBe("Design: Audit UI")
  expect(editorToken(state.update({ selection: { anchor: to } }).state)).toBeNull()
  expect(editorBadges(editor(text, badges))).toEqual(badges)
  expect(editorBadges(editor("Use $HOME and $20 with /tmp"))).toEqual([])
})

test("inserting or deleting text before an inline skill moves its range", () => {
  let state = pick(editor("Use $des"), skill)
  state = state.update({ changes: { from: 0, to: 4, insert: "First\n" } }).state
  expect(editorBadges(state)).toEqual([{ from: 6, to: 22, kind: "skill" }])
  state = state.update({ changes: { from: 0, to: 6 } }).state
  expect(editorBadges(state)).toEqual([{ from: 0, to: 16, kind: "skill" }])
  state = state.update({ changes: { from: 5, to: 7 } }).state
  expect(editorBadges(state)).toEqual([])
})

test("undo and redo restore the text, caret and selected badge together", () => {
  let state = pick(editor("$des"), skill)
  const target = {
    get state() {
      return state
    },
    dispatch: (tr: Transaction) => {
      state = tr.state
    },
  }
  expect(undo(target)).toBe(true)
  expect(state.doc.toString()).toBe("$des")
  expect(editorBadges(state)).toEqual([])
  expect(redo(target)).toBe(true)
  expect(editorBadges(state)).toHaveLength(1)
  expect(backspaceBadge(target)).toBe(true)
  expect(state.doc.toString()).toBe("")
  expect(editorBadges(state)).toEqual([])
  expect(undo(target)).toBe(true)
  expect(state.doc.toString()).toBe("$design:audit-ui ")
  expect(editorBadges(state)).toHaveLength(1)
})

test("trimmed messages keep the correct offsets when sent", () => {
  const state = pick(editor("  /re"), review)
  expect(trimPrompt(state.doc.toString(), editorBadges(state))).toEqual({
    prompt: "/review",
    badges: [{ from: 0, to: 7, kind: "command" }],
  })
})

test("slash skills keep their invocation prefix and arguments", () => {
  const state = editor("/aud src/index.ts").update({ selection: { anchor: 4 } }).state
  const next = pick(state, { name: "audit", kind: "slashSkill", description: "" })
  expect(next.doc.toString()).toBe("/audit src/index.ts")
  expect(editorBadges(next)).toEqual([{ from: 0, to: 6, kind: "skill" }])
  expect(next.selection.main.head).toBe(7)
})
