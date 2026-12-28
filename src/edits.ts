import type { Badge } from "./badges"
import type { Turn } from "./workspace"

type Content = { text: string; files: string[]; badges: Badge[] }
export type Draft = Content & { edit?: { id: string; previous: Content } }
export const emptyDraft: Draft = { text: "", files: [], badges: [] }

export function editDraft(turn: Turn, previous: Draft): Draft {
  return {
    text: turn.prompt,
    files: turn.files,
    badges: turn.badges,
    edit: { id: turn.id, previous },
  }
}

export function groupVersions(turns: Turn[]) {
  const groups: Turn[][] = []
  for (const turn of turns) {
    const group = groups.at(-1)
    if (group && turn.replaces && group.at(-1)?.id === turn.replaces) group.push(turn)
    else groups.push([turn])
  }
  return groups
}
