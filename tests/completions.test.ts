import { expect, test } from "bun:test"
import { choiceText, choicesFor, matchesFor, replaceToken, tokenAt, type Entry } from "../src/completions"

const entries: Entry[] = [
  { kind: "command", name: "code-review", description: "Code review" },
  { kind: "command", name: "model", description: "Custom command" },
  { kind: "slashSkill", name: "review", description: "Review" },
  { kind: "skill", name: "design:review", description: "Design review" },
]

test("only complete commands at the start and skill names at word boundaries", () => {
  for (const text of [
    "file/path",
    "https://example.org",
    "/usr/bin",
    "Use /tmp",
    "costs $5",
    "$10.00",
    "$HOME/bin",
    "text$thing",
    "```sh\n$cmd",
  ]) {
    expect(tokenAt(text, text.length)).toBeNull()
  }
  expect(tokenAt("/usr/bin", 4)).toBeNull()
  expect(tokenAt("  /rev", 6)?.query).toBe("rev")
  const text = "📝 use ($design:rev"
  expect(tokenAt(text, text.length)?.query).toBe("design:rev")
})

test("completion replaces only the token around the caret and retains arguments", () => {
  const text = "/review file.ts"
  const token = tokenAt(text, 3)!
  expect(replaceToken(text, token, "/code-review")).toEqual({ text: "/code-review file.ts", cursor: 13 })
  const sentence = "Use $des, please"
  expect(replaceToken(sentence, tokenAt(sentence, 8)!, "$design")).toEqual({
    text: "Use $design, please",
    cursor: 11,
  })
  expect(replaceToken("/s", tokenAt("/s", 2)!, "$")).toEqual({ text: "$", cursor: 1 })
  expect(replaceToken("$des", tokenAt("$des", 4)!, "$design")).toEqual({ text: "$design ", cursor: 8 })
})

test("rank matching names and keep commands separate from skills", () => {
  const choices = choicesFor("claude", entries, false)
  const commands = matchesFor(choices, tokenAt("/REV", 4)!)
  expect(commands.map((item) => item.name)).toEqual(["review", "code-review", "design:review"])
  const skills = matchesFor(choices, tokenAt("$", 1)!)
  expect(skills.map((item) => item.name)).toEqual(["review", "design:review"])
  expect(choiceText(skills[0], "$")).toBe("$review")
  expect(choiceText(skills[0], "/")).toBe("/review")
  expect(choiceText(skills[1], "/")).toBe("$design:review")
})

test("keep app actions distinct from agent commands", () => {
  const choices = choicesFor("claude", entries, false)
  expect(choices.find((c) => c.name === "model")?.action).toBeUndefined()
  expect(choices.find((c) => c.action === "model")?.name).toBe("app:model")
  expect(choices.some((c) => c.action === "stop")).toBe(false)
  const codex = choicesFor("codex", [], true)
  expect(codex.some((c) => c.action === "stop")).toBe(true)
  expect(codex.filter((c) => !c.action).map((c) => c.name)).toEqual(["review", "compact"])
})
