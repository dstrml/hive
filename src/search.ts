export function searchPattern(query: string) {
  const literal = query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")
  return new RegExp("(" + literal + ")", "giu")
}

function ranges(nodes: Text[], pattern: RegExp, matches: Range[]) {
  const text = nodes.map((node) => node.data).join("")
  let index = 0
  let offset = 0
  function locate(position: number) {
    while (position >= offset + nodes[index].length && index < nodes.length - 1) {
      offset += nodes[index++].length
    }
    return nodes[index]
  }
  for (const match of text.matchAll(pattern)) {
    const range = document.createRange()
    const end = match.index + match[0].length
    const startNode = locate(match.index)
    range.setStart(startNode, match.index - offset)
    const endNode = locate(end - 1)
    range.setEnd(endNode, end - offset)
    matches.push(range)
  }
}

export function findMatches(transcript: HTMLElement, query: string) {
  const matches: Range[] = []
  if (!query) return matches
  const pattern = searchPattern(query)
  for (const message of transcript.querySelectorAll("[data-message-text]")) {
    const walker = document.createTreeWalker(message, NodeFilter.SHOW_TEXT)
    let block: Element | null = null
    let nodes: Text[] = []
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const parent = node.parentElement
      if (!parent || parent.closest("button") || !node.textContent) continue
      const container = parent.closest("p, li, pre, h1, h2, h3, h4, h5, h6, th, td")
      if (block !== container && nodes.length) {
        ranges(nodes, pattern, matches)
        nodes = []
      }
      block = container
      nodes.push(node as Text)
    }
    if (nodes.length) ranges(nodes, pattern, matches)
  }
  return matches
}
