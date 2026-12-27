# Roost

Roost is a macOS app for chatting with Codex, Claude Code, Antigravity, and OpenCode. Organize chats by project, run agents side by side, and continue conversations you started in Terminal.

## Get started

Roost requires macOS 13 or later. Install at least one supported agent’s command-line tool and sign in from Terminal. Roost uses each agent’s existing account, models, and permissions.

1. Download `Roost-aarch64.dmg` for Apple Silicon or `Roost-x86_64.dmg` for Intel from the latest Roost release.
2. Open the disk image and drag Roost into Applications.
3. Open Roost and choose an agent in the sidebar. A green dot means Roost found the command-line tool.
4. Press ⌘O to open a trusted project folder, then ⌘N to start a chat.

If an agent is missing, open **Settings → Local agents → Refresh**. For a custom installation, see [Agent connections](#agent-connections).

## Projects and chats

Each chat keeps its original agent, working folder, and session ID. Choosing another agent starts a new chat. You can run several chats at once. Agents working in the same folder can see and change the same files.

Projects start collapsed. The first time you expand a folder, Roost looks for existing agent chats there. A history icon marks discovered chats. Use **Refresh chats** to check again or ⌘K to search by title.

Opening a discovered chat saves a copy of its visible messages in Roost. Follow-ups use the original agent session. Messages added in another app after import won’t appear in the saved copy.

Roost shows permission requests from the agent. Actions the agent already has permission to perform may run without a prompt. Press Escape to stop a response.

## Writing a message

Use the plus button or drag files into the composer to reference local paths. The agent needs permission to read them.

Type `/` at the start of a message for commands or `$` in a prompt for skills. Use ↑ and ↓ to browse, Tab to insert, Enter to choose, and Escape to dismiss. Suggestions depend on the agent and project.

Roost supports `/model`, `/permissions`, `/files`, `/new`, `/resume`, `/skills`, `/settings`, and `/stop`. If an agent uses the same command name, the Roost action appears with an `app:` prefix. Codex also supports `/review` with optional instructions and `/compact` in an existing conversation.

Replies support Markdown and inline images. Relative image paths start in the chat’s working folder. Click an image to enlarge it and press Escape to close it.

### Voice dictation

On Apple Silicon, click the microphone or press ⌘D to download the speech model on first use (about 700 MB). Roost transcribes speech on your Mac and keeps audio in memory.

Click the microphone or press ⌘D to start recording. Click again or press Enter to transcribe. You can also hold ⌘D and release it to finish. Press Escape to cancel or right-click the microphone to choose an input. Recordings stop after 60 seconds. You can edit the text before sending it.

## Updates

Roost checks for updates when it opens. Choose **Update**, **Skip This Version**, or **Later**. To revisit a skipped version, use **Settings → Check for Updates**. If an agent or dictation is active, or you have an unsent draft, Roost waits for you to restart.

## Local data and privacy

Roost stores chats and project paths in `~/Library/Application Support/org.dstrml.roost/workspace.sqlite3`. Chats without a project use a folder under `chats/` beside the database. Speech models live under `dictation/models/`.

**Hide from Roost** and **Delete chat** leave the agent’s own history and project files intact. Deleting a chat removes its local transcript from Roost.

Local image previews support files up to 32 MiB in the working folder or attached to the message. Roost also displays embedded images and fetches HTTPS images directly from their hosts without sending a referrer.

## Development

Roost uses Tauri, Rust, React, and TypeScript. Install Bun, Rust, and the Xcode command line tools. Run these commands from the project root.

```sh
bun install
bun run dev
```

Development builds only check for updates on request and never install them.

Run `bun run test` for the frontend and Rust tests. The tests use simulated agent processes and temporary databases.

Build a local app with `bun run tauri build --bundles app`. The output is `src-tauri/target/release/bundle/macos/Roost.app`.

### Agent connections

The Rust adapters communicate with installed tools over standard input and output. To override automatic detection, set the corresponding environment variable to the executable’s absolute path before starting Roost.

- Codex uses `codex app-server` with `CODEX_EXECUTABLE`.
- Claude Code uses bidirectional `stream-json` with `CLAUDE_EXECUTABLE`.
- Antigravity uses `agy acp` with `AGY_EXECUTABLE`.
- OpenCode uses `opencode acp` with `OPENCODE_EXECUTABLE`.
