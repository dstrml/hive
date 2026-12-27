# Roost

A macOS desktop app for chatting with local coding agents. Built with Tauri, Rust, React and TypeScript.

## Run

Install Bun, Rust and the Xcode command line tools. Install at least one agent CLI and sign in from Terminal.

```sh
bun install
bun run dev
```

Use `bun run test` for the composer and Rust tests. They use simulated agent processes and a temporary database. Build the Mac app with `bun run tauri build --bundles app`. The result is `src-tauri/target/release/bundle/macos/Roost.app`.

## Use

Choose an agent in the sidebar. Use ⌘O to open a trusted folder, ⌘N for a new chat, ⌘K to search, and Escape to stop a response. The plus button and drag and drop add local paths to the message. The CLI needs permission to read those paths.

On Apple Silicon Macs, click the microphone or tap ⌘D to start dictating. Click again or press Enter to transcribe. You can also hold ⌘D and release it to finish. Escape cancels. Right-click the microphone to choose an input. Recordings stop after 60 seconds. Text is inserted at the cursor for editing before you send it.

Dictation runs on this Mac. On first use, click the microphone or press ⌘D. Roost downloads and verifies its own copy of Parakeet v3 and ONNX Runtime (about 704 MB) in `~/Library/Application Support/org.dstrml.roost/dictation/models/`. Once ready, click the microphone or press ⌘D again to record. Roost keeps audio in memory.

Type `/` at the start of a message for commands, or `$` in a prompt for skills. Use ↑ and ↓ to move, Tab to insert, Enter to choose, and Escape to dismiss. Suggestions depend on the agent and folder.

Use `/model`, `/permissions`, `/files`, `/new`, `/resume`, `/skills`, `/settings`, or `/stop` for workspace actions. If an agent uses the same command name, the app action appears with an `app:` prefix. Codex supports `/review` with optional instructions and `/compact` in an existing conversation.

Markdown images such as `![Diagram](docs/diagram.png)` appear in replies. Relative paths start in the chat's working folder. Local previews support files up to 32 MiB in that folder or attached to that message. Embedded images and HTTPS images also display inline. HTTPS images load directly from their host without a referrer. Click an image to enlarge it and press Escape to close.

Each chat keeps its original agent, folder and CLI session ID. Selecting another agent starts a new chat. Chats can run at the same time. Edits in the same project affect the same files.

Projects start collapsed. Roost checks each folder once per app session, the first time you expand it or choose **Refresh chats**. Reopening the folder uses the saved results. The history icon marks chats found in the agent’s own history. Search matches their titles.

Opening a discovered chat saves a copy of its visible messages in Roost. Follow-ups use the original agent session and working folder. Messages added in another app after import aren’t mirrored into the saved copy. **Hide from Roost** and **Delete chat** leave the agent’s original chat intact.

## Connections

The Rust adapters use the installed CLIs over standard input and output. Codex uses `codex app-server`, Claude uses bidirectional `stream-json`, and Antigravity and OpenCode use `agy acp` and `opencode acp`. For custom installs, set the absolute path in `CODEX_EXECUTABLE`, `CLAUDE_EXECUTABLE`, `AGY_EXECUTABLE` or `OPENCODE_EXECUTABLE` before starting the app.

Roost saves chats and project paths in `~/Library/Application Support/org.dstrml.roost/workspace.sqlite3`. Chats without a project get a folder under `chats/` beside the database. Deleting a chat removes its local transcript from the app. Files and the CLI's own session history remain.

Each CLI uses its own sign-in, model provider and access settings. A green dot means the executable was found. The app shows permission requests sent by the CLI. Actions already permitted by the CLI may run without a prompt.
