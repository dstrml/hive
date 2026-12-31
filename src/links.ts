import { defaultUrlTransform } from "react-markdown"

export function linkSource(url: string) {
  return defaultUrlTransform(url) || (localFilePath(url) ? url : "")
}

export function localFilePath(source: string) {
  try {
    let path = source.split(/[?#]/, 1)[0]
    if (/^file:\/\//i.test(path)) {
      const file = new URL(path)
      if (file.hostname) return
      path = file.pathname.replace(/^\/([a-z]:\/)/i, "$1")
    }
    path = decodeURIComponent(path)
    if (!path || /^[\\/]{2}|[\x00-\x1f]/.test(path)) return
    if (/^[a-z][a-z\d+.-]*:/i.test(path) && !/^[a-z]:[\\/]/i.test(path)) return
    return path
  } catch {
    return
  }
}
