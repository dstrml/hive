import { invertedEffects, isolateHistory } from "@codemirror/commands"
import {
  StateEffect,
  StateField,
  type EditorState,
  type StateCommand,
  type TransactionSpec,
} from "@codemirror/state"
import { Decoration, EditorView, WidgetType, type DecorationSet } from "@codemirror/view"
import { replaceToken, tokenAt, type Choice, type Token } from "./completions"

export type Badge = { from: number; to: number; kind: "command" | "skill" }

export function badgeLabel(value: string) {
  return value
    .slice(1)
    .replace(/[-_]+/g, " ")
    .replace(/:/g, ": ")
    .replace(/\b(ai|api|cli|css|html|mcp|pdf|pr|svg|ui|ux)\b/gi, (word) => word.toUpperCase())
    .replace(/(^| )\p{L}/gu, (s) => s.toUpperCase())
}

export function trimPrompt(text: string, badges: Badge[]) {
  const start = text.length - text.trimStart().length
  return {
    prompt: text.trim(),
    badges: badges.map(({ from, to, kind }) => ({ from: from - start, to: to - start, kind })),
  }
}

function removeBadge(state: EditorState, from: number, to: number) {
  if (state.sliceDoc(to, to + 1) === " ") to++
  return state.update({
    changes: { from, to },
    selection: { anchor: from },
    annotations: isolateHistory.of("full"),
    userEvent: "delete",
  })
}

class BadgeWidget extends WidgetType {
  constructor(
    readonly value: string,
    readonly kind: Badge["kind"],
  ) {
    super()
  }

  eq(other: BadgeWidget) {
    return this.value === other.value && this.kind === other.kind
  }

  toDOM(view: EditorView) {
    const chip = document.createElement("span")
    chip.className = "prompt-badge " + this.kind
    chip.title = this.value
    const label = document.createElement("span")
    label.className = "ellipsis"
    label.textContent = badgeLabel(this.value)
    const remove = document.createElement("button")
    remove.type = "button"
    remove.tabIndex = -1
    remove.setAttribute("aria-label", "Remove " + this.value)
    remove.textContent = "×"
    remove.onmousedown = (event) => event.preventDefault()
    remove.onclick = () => {
      const from = view.posAtDOM(chip)
      view.dispatch(removeBadge(view.state, from, from + this.value.length))
      view.focus()
    }
    chip.append(label, remove)
    return chip
  }
}

function decoration(value: string, badge: Badge) {
  return Decoration.replace({ widget: new BadgeWidget(value, badge.kind) }).range(badge.from, badge.to)
}

const restore = StateEffect.define<DecorationSet>()
const insert = StateEffect.define<Badge>()

const badgeField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(previous, transaction) {
    let next = previous.map(transaction.changes)
    const doc = transaction.newDoc
    if (transaction.docChanged && next.size) {
      next = next.update({
        filter(from, to, mark) {
          if (doc.sliceString(from, to) !== mark.spec.widget.value) return false
          if (mark.spec.widget.value[0] === "/") {
            if (doc.sliceString(0, from).trim()) return false
          } else if (from && !/[\s([{>]/.test(doc.sliceString(from - 1, from))) return false
          return to === doc.length || /[\s.,:;!?)\]}]/.test(doc.sliceString(to, to + 1))
        },
      })
    }
    for (const effect of transaction.effects) {
      if (effect.is(restore)) next = effect.value
      if (effect.is(insert)) {
        const badge = effect.value
        next = next.update({ add: [decoration(doc.sliceString(badge.from, badge.to), badge)] })
      }
    }
    return next
  },
  provide: (field) => [
    EditorView.decorations.from(field),
    EditorView.atomicRanges.of((view) => view.state.field(field)),
    invertedEffects.of((tr) =>
      tr.docChanged || tr.effects.some((e) => e.is(insert) || e.is(restore))
        ? [restore.of(tr.startState.field(field))]
        : [],
    ),
  ],
})

export function badgeExtension(badges: Badge[]) {
  return badgeField.init((state) =>
    Decoration.set(badges.map((badge) => decoration(state.sliceDoc(badge.from, badge.to), badge))),
  )
}

export function editorBadges(state: EditorState): Badge[] {
  const badges: Badge[] = []
  for (const it = state.field(badgeField).iter(); it.value; it.next()) {
    badges.push({ from: it.from, to: it.to, kind: it.value.spec.widget.kind })
  }
  return badges
}

export function editorToken(state: EditorState) {
  const { empty, head } = state.selection.main
  if (!empty) return null
  const token = tokenAt(state.doc.toString(), head)
  if (!token) return null
  const badge = state.field(badgeField).iter(token.start)
  return badge.value && badge.from === token.start ? null : token
}

export function complete(state: EditorState, token: Token, value: string, choice?: Choice): TransactionSpec {
  const text = state.doc.toString()
  const next = replaceToken(text, token, value)
  const from = token.start
  const to = from + value.length
  const suffixLength = text.length - token.end
  return {
    changes: { from, to: token.end, insert: next.text.slice(from, next.text.length - suffixLength) },
    selection: { anchor: next.cursor },
    effects: choice ? insert.of({ from, to, kind: choice.kind === "command" ? "command" : "skill" }) : [],
    annotations: isolateHistory.of("full"),
    userEvent: "input.complete",
    scrollIntoView: true,
  }
}

export const backspaceBadge: StateCommand = ({ state, dispatch }) => {
  const { empty, head } = state.selection.main
  if (!empty || !head) return false
  const badge = state.field(badgeField).iter(head - 1)
  if (!badge.value || badge.to !== head - 1 || state.sliceDoc(head - 1, head) !== " ") return false
  dispatch(removeBadge(state, badge.from, badge.to))
  return true
}
