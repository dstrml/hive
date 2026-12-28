export const macOS = navigator.platform.startsWith("Mac")
const windows = navigator.platform.startsWith("Win")

export const shortcut = (key: string) => (macOS ? "⌘" : "Ctrl+") + key
export const openFolderLabel = macOS ? "Open in Finder" : windows ? "Open in File Explorer" : "Open folder"
export const openTerminalLabel = windows ? "Open in Command Prompt" : "Open in Terminal"
