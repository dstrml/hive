import { defaultUrlTransform } from "react-markdown"

export function linkSource(url: string) {
  return defaultUrlTransform(url) || (localFilePath(url) ? url : "")
}

export function localFilePath(source: string) {
  try {
    // Markdown can collapse the two leading backslashes in a Windows \\?\ prefix.
    const escaped = source.replace(/^(?:\\|%5c){1,2}\?(?=\\|%5c)/i, "%5C%5C%3F")
    let path = escaped.split(/[?#]/, 1)[0]
    if (/^file:\/\//i.test(path)) {
      const file = new URL(path)
      if (file.hostname) return
      path = file.pathname.replace(/^\/([a-z]:\/)/i, "$1")
    }
    path = decodeURIComponent(path)
    if (!path || /[\x00-\x1f]/.test(path)) return
    if (/^[\\/]{2}/.test(path) && !/^\\\\\?\\[a-z]:\\/i.test(path)) return
    if (/^[a-z][a-z\d+.-]*:/i.test(path) && !/^[a-z]:[\\/]/i.test(path)) return
    return path
  } catch {
    return
  }
}
