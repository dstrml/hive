# Hive

Hive is a desktop app for chatting with Codex, Claude Code, Antigravity, and OpenCode. Organize chats by project, run agents side by side, and continue conversations you started in your terminal.

## Get started

Install at least one supported agent’s command-line tool and sign in from your terminal. Hive uses each agent’s existing account, models, and permissions. Choose the download for your computer from the latest Hive release.

- **Windows x64** · Run `Hive-windows-x86_64-setup.exe`.
- **Linux** · Choose `x86_64` for x64 or `aarch64` for ARM64. Install the `.deb` on Debian or Ubuntu, or make the `.AppImage` executable and run it.
- **macOS 13 or later** · Open `Hive-aarch64.dmg` for Apple Silicon or `Hive-x86_64.dmg` for Intel. Drag Hive into Applications.

Open Hive and choose an agent in the sidebar. A green dot means Hive found the command-line tool. Press Ctrl+O to open a trusted project folder, then Ctrl+N to start a chat. On Mac, use ⌘ instead of Ctrl.

If an agent is missing, open **Settings → Local agents → Refresh**. For a custom installation, see [Agent connections](#agent-connections).

## Projects and chats

Each chat keeps its original agent, working folder, and session ID. Choosing another agent starts a new chat. You can run several chats at once. Agents working in the same folder can see and change the same files.

Hive checks for existing agent chats once when you add a project. Projects start collapsed. Expanding a folder shows saved results, with a history icon next to discovered chats.

Choose **Search chats** in the sidebar or press Ctrl+K (⌘K on Mac) to search chat titles and saved messages across projects. Select a matching preview to jump to that message. Until you open a discovered chat, Hive can only search its title.

Press Ctrl+F (⌘F on Mac) to find text in the current chat. Enter moves to the next match, Shift+Enter goes back, and Esc closes search.

Opening a discovered chat saves a copy of its visible messages in Hive. Follow-ups use the original agent session. Messages added in another app after import won’t appear in the saved copy.

Hive shows permission requests from the agent. Actions the agent already has permission to perform may run without a prompt. Press Escape to stop a response.

## Writing a message

Use the plus button or drag files into the composer to reference local paths. The agent needs permission to read them.

Type `/` at the start of a message for commands or `$` in a prompt for skills. Use ↑ and ↓ to browse, Tab to insert, Enter to choose, and Escape to dismiss. Suggestions depend on the agent and project.

Hive supports `/model`, `/permissions`, `/files`, `/new`, `/resume`, `/skills`, `/settings`, and `/stop`. If an agent uses the same command name, the Hive action appears with an `app:` prefix. Codex also supports `/review` with optional instructions and `/compact` in an existing conversation.

Replies support Markdown and inline images. Relative image paths start in the chat’s working folder. Click an image to enlarge it and press Escape to close it.

The first ring below the composer shows how much of your weekly allowance you’ve used. The second shows how much of the current chat’s context window is in use. Click either ring for details. A dash means the agent hasn’t reported that figure.

### System prompts

Open **Settings → System prompt**, choose an agent, and enter instructions for its chats across all projects. Hive saves changes automatically on this device and sends them with your next message. Choose **Clear** to stop sending them.

Codex receives developer instructions. Claude adds your text to its default system prompt. Antigravity and OpenCode use the ACP system prompt when supported. Otherwise, Hive appends the instructions to each request, so they may appear in the agent’s own history.

### Voice dictation

On Apple Silicon, click the microphone or press ⌘D to download the speech model on first use (about 700 MB). Hive transcribes speech on your Mac and keeps audio in memory.

Click the microphone or press ⌘D to start recording. Click again or press Enter to transcribe. You can also hold ⌘D and release it to finish. Press Escape to cancel or right-click the microphone to choose an input. Recordings stop after 60 seconds. You can edit the text before sending it.

## Updates

Hive checks for updates when it opens. Choose **Update**, **Skip This Version**, or **Later**. To revisit a skipped version, use **Settings → Check for Updates**. If an agent or dictation is active, or you have an unsent draft, Hive waits for you to restart.

## Local data and privacy

Hive stores chats and project paths in `workspace.sqlite3` in its local data folder. Chats without a project use a folder under `chats/` beside the database. Speech models live under `dictation/models/`.

- Windows uses `%LOCALAPPDATA%\org.dstrml.hive`.
- Linux uses `$XDG_DATA_HOME/org.dstrml.hive`, normally `~/.local/share/org.dstrml.hive`.
- macOS uses `~/Library/Application Support/org.dstrml.hive`.

**Hide from Hive** and **Delete chat** leave the agent’s own history and project files intact. Deleting a chat removes its local transcript from Hive.

Local image previews support files up to 32 MiB in the working folder or attached to the message. Hive also displays embedded images and fetches HTTPS images directly from their hosts without sending a referrer.

## Development

Hive uses Tauri, Rust, React, and TypeScript. Install Bun, Rust, and the [Tauri prerequisites for your platform](https://v2.tauri.app/start/prerequisites/). Run these commands from the project root.

```sh
bun install
bun run dev
```

Development builds only check for updates on request and never install them.

Run `bun run test` for the frontend and Rust tests. The tests use simulated agent processes and temporary databases.

Build the packages for your platform with `bun run tauri build`. The output is in `src-tauri/target/release/bundle/`.

### Agent connections

The Rust adapters communicate with installed tools over standard input and output. To override automatic detection, set the corresponding environment variable to the executable’s absolute path before starting Hive.

- Codex uses `codex app-server` with `CODEX_EXECUTABLE`.
- Claude Code uses bidirectional `stream-json` with `CLAUDE_EXECUTABLE`.
- Antigravity uses `agy acp` with `AGY_EXECUTABLE`.
- OpenCode uses `opencode acp` with `OPENCODE_EXECUTABLE`.
