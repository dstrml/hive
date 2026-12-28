function highlightText(range: Range) {
  const root = range.commonAncestorContainer
  if (root instanceof Text) return new Highlight(range)

  const highlight = new Highlight()
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (!range.intersectsNode(node) || node.parentElement?.closest("button")) continue
    const fragment = document.createRange()
    fragment.selectNodeContents(node)
    if (node === range.startContainer) fragment.setStart(node, range.startOffset)
    if (node === range.endContainer) fragment.setEnd(node, range.endOffset)
    if (!fragment.collapsed) highlight.add(fragment)
  }
  return highlight
}

export function updateMessageSelection() {
  CSS.highlights?.delete("message-text")
  const selection = document.getSelection()
  if (!selection?.rangeCount || selection.isCollapsed) return
  const anchor = selection.anchorNode
  const origin = anchor instanceof Element ? anchor : anchor?.parentElement
  if (origin?.closest("input, textarea, [contenteditable=true]")) return

  const message = origin?.closest("[data-message-text]")
  if (!message || origin?.closest("button")) {
    selection.removeAllRanges()
    return
  }
  if (!message.contains(selection.focusNode)) {
    const backwards = message.contains(selection.getRangeAt(0).endContainer)
    selection.extend(message, backwards ? 0 : message.childNodes.length)
  }
  if (!selection.isCollapsed && CSS.highlights) {
    CSS.highlights.set("message-text", highlightText(selection.getRangeAt(0)))
  }
}
