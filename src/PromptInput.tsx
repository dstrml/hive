import { history, historyKeymap, insertNewline, standardKeymap } from "@codemirror/commands"
import { EditorState, Prec } from "@codemirror/state"
import { EditorView, keymap, placeholder } from "@codemirror/view"
import { useLayoutEffect, useRef, type RefObject } from "react"
import { backspaceBadge, badgeExtension, editorBadges } from "./badges"
import type { useCompletions } from "./CommandMenu"
import type { Workspace } from "./workspace"

type InputProps = { w: Workspace; completions: ReturnType<typeof useCompletions> }

function promptState(latest: RefObject<InputProps>) {
  const { draft, id } = latest.current.w
  return EditorState.create({
    doc: draft.text,
    selection: { anchor: draft.text.length },
    extensions: [
      EditorView.lineWrapping,
      EditorView.contentAttributes.of({ "aria-label": "Message", "aria-autocomplete": "list" }),
      placeholder(id ? "Send a follow-up" : "Describe a task, / for commands, $ for skills"),
      badgeExtension(draft.badges),
      history(),
      Prec.highest(
        EditorView.domEventHandlers({
          keydown(event, editor) {
            if (editor.composing || event.isComposing) return false
            latest.current.completions.keyDown(event)
            return event.defaultPrevented
          },
          blur() {
            latest.current.completions.onBlur()
          },
        }),
      ),
      keymap.of([
        { key: "Backspace", run: backspaceBadge },
        { key: "Shift-Enter", run: insertNewline },
        ...historyKeymap,
        ...standardKeymap,
      ]),
      EditorView.updateListener.of(({ state, docChanged, selectionSet }) => {
        if (docChanged) {
          latest.current.w.setDraft({ text: state.doc.toString(), badges: editorBadges(state) })
        }
        if (docChanged || selectionSet) latest.current.completions.update(state)
      }),
    ],
  })
}

export function PromptInput(props: InputProps) {
  const { input, draft } = props.w
  const { expanded, activeOption } = props.completions
  const host = useRef<HTMLDivElement>(null)
  const latest = useRef(props)
  useLayoutEffect(() => {
    latest.current = props
  })

  useLayoutEffect(() => {
    const view = new EditorView({ parent: host.current!, state: promptState(latest) })
    input.current = view
    return () => {
      input.current = null
      view.destroy()
    }
  }, [input])

  useLayoutEffect(() => {
    const view = input.current
    if (view && view.state.doc.toString() !== draft.text) {
      view.setState(promptState(latest))
      latest.current.completions.onBlur()
    }
  }, [input, draft.text])

  useLayoutEffect(() => {
    const field = input.current?.contentDOM
    if (!field) return
    if (expanded) field.setAttribute("aria-controls", "composer-choices")
    else field.removeAttribute("aria-controls")
    if (activeOption) field.setAttribute("aria-activedescendant", activeOption)
    else field.removeAttribute("aria-activedescendant")
  }, [input, expanded, activeOption])

  return <div className="prompt-input" ref={host} />
}
