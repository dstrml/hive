import { isolateHistory } from "@codemirror/commands"
import type { EditorState } from "@codemirror/state"

export const holdDelay = 400
export const levelCount = 32

export function insertSpeech(state: EditorState, transcript: string) {
  const text = transcript.trim()
  if (!text) return null
  const { from, to } = state.selection.main
  const left = state.sliceDoc(Math.max(0, from - 1), from)
  const right = state.sliceDoc(to, to + 1)
  const before = left && !/[\s([{]/.test(left) && !/^[.,;:!?]/.test(text) ? " " : ""
  const after = !right || !/[\s.,;:!?)\]}]/.test(right) ? " " : ""
  return state.update(state.replaceSelection(before + text + after), {
    annotations: isolateHistory.of("full"),
    userEvent: "input.dictation",
    scrollIntoView: true,
  })
}
