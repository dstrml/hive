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

Release builds check for updates when Roost opens. Choose **Update**, **Skip This Version**, or **Later**. Use **Settings → Check for Updates** to see a skipped version again. Roost waits for you to restart if you have running agents, active dictation, or unsent drafts. Development builds only check on request and never install updates.

Choose an agent in the sidebar. Use ⌘O to open a trusted folder, ⌘N for a new chat, ⌘K to search, and Escape to stop a response. The plus button and drag and drop add local paths to the message. The CLI needs permission to read those paths.

On Apple Silicon Macs, click the microphone or tap ⌘D to start dictating. Click again or press Enter to transcribe. You can also hold ⌘D and release it to finish. Escape cancels. Right-click the microphone to choose an input. Recordings stop after 60 seconds. Text is inserted at the cursor for editing before you send it.

Dictation runs on this Mac. On first use, click the microphone or press ⌘D. Roost downloads and verifies Parakeet v3 in `~/Library/Application Support/org.dstrml.roost/dictation/models/`. Notarized builds include ONNX Runtime. Other builds download it with the model. The total download is about 700 MB. Once ready, click the microphone or press ⌘D again to record. Roost keeps audio in memory.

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

## Releases

For a test build, open **Actions → Release → Run workflow** and select Apple Silicon, Intel, or both. Manual runs upload DMGs and debug symbols without publishing a release.

Before the first tagged release, generate a dedicated updater key pair once with `bun run tauri signer generate -w ~/.tauri/roost.key`. Back up the key and password securely. Installed copies trust the original key for future updates.

In **Settings → Secrets and variables → Actions** on GitHub, set the variable `TAURI_SIGNING_PUBLIC_KEY` to the contents of `roost.key.pub`. Set the secret `TAURI_SIGNING_PRIVATE_KEY` to the contents of `roost.key` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` to its password if you used one. The workflow embeds only the public key in the app.

Roost needs a public release feed. By default, releases go to this repository. To keep the source private, set the variable `ROOST_RELEASE_REPO` to a separate public GitHub repository such as `owner/roost-releases`. Give it an initial commit and set the secret `ROOST_RELEASE_TOKEN` to a fine-grained token with **Contents** read and write access to that repository. This publishes the release notes and binaries there. Choose the destination before distributing the first build.

To publish, match the version in `package.json`, `src-tauri/tauri.conf.json`, and `src-tauri/Cargo.toml`. Update `src-tauri/Cargo.lock` and add a matching heading such as `## 0.1.0` to the [changelog](.github/release/CHANGELOG.md). Push the matching tag, such as `v0.1.0`. The workflow publishes both DMGs, signed update archives, `latest.json`, and `SHA256SUMS`. Tags like `v0.1.0-beta.1` create prereleases outside the stable feed.

Apple signing is separate. Without Apple credentials, the workflow uses ad-hoc signing and Gatekeeper may block the app. To distribute a notarized app, configure these GitHub Actions secrets in Roost.

- For signing, set `MACOS_CERTIFICATE` to a base64-encoded Developer ID Application .p12 file and set `MACOS_CERTIFICATE_PASSWORD`. Optionally set `MACOS_SIGNING_IDENTITY` to select a certificate and `MACOS_PROVISIONING_PROFILE` to a base64-encoded profile.
- For notarization, also set `APPLE_NOTARIZATION_KEY` to the raw contents of the App Store Connect .p8 file, along with `APPLE_NOTARIZATION_KEY_ID`, `APPLE_NOTARIZATION_ISSUER_ID`, and `APPLE_NOTARIZATION_TEAM` (the Apple team ID).
