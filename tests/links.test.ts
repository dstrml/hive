import { expect, test } from "bun:test"
import { createElement } from "react"
import { renderToStaticMarkup } from "react-dom/server"
import Markdown from "react-markdown"
import { linkSource, localFilePath } from "../src/links"

function markdownPath(destination: string) {
  let path: string | undefined
  renderToStaticMarkup(
    createElement(Markdown, {
      children: "[Download](" + destination + ")",
      urlTransform: linkSource,
      components: {
        a: ({ href }) => {
          path = localFilePath(href ?? "")
          return null
        },
      },
    }),
  )
  return path
}

test("Markdown file links preserve relative paths and decode absolute paths once", () => {
  const sample = "output/The-Time-Machine-Print-Sample.zip"
  const root = "/Users/test/Library/Application%20Support/org.dstrml.hive/chats/example/"
  expect(markdownPath("./" + sample)).toBe("./" + sample)
  expect(markdownPath(root + sample)).toBe(decodeURIComponent(root) + sample)
  expect(markdownPath("file:///tmp/100%25%20%2B%20%2520.pdf#page=2")).toBe("/tmp/100% + %20.pdf")
  expect(markdownPath("C:\\output\\sample.zip")).toBe("C:\\output\\sample.zip")
  expect(markdownPath("file:///C:/output/sample.zip")).toBe("C:/output/sample.zip")
})

test("extended Windows drive paths survive Markdown and URL decoding", () => {
  const file = "\\\\?\\C:\\output\\sample.png"
  expect(markdownPath(file)).toBe(file)
  expect(markdownPath(encodeURIComponent(file))).toBe(file)
  expect(localFilePath(file + "?v=2#preview")).toBe(file)
  expect(markdownPath("\\\\?\\UNC\\server\\share\\image.png")).toBeUndefined()
  expect(localFilePath("\\\\.\\PhysicalDrive0")).toBeUndefined()
})

test("web links, remote hosts, unsupported schemes and malformed paths are never local files", () => {
  expect(linkSource("https://example.com")).toBe("https://example.com")
  for (const url of [
    "https://example.com", "javascript:alert", "mailto:user@example.com", "data:text/plain,test",
    "file://server/share", "//server/share", "%5C%5Cserver/share", "#heading", "bad%ff", "a%00b",
  ]) {
    expect(localFilePath(linkSource(url))).toBeUndefined()
  }
})
