# Releasing Hive

## Publish a release

The first release uses only the installation instructions in [body.md](body.md). With no existing release tags, `script/release 0.1.0` tags the current commit directly if the project version is already `0.1.0`. It leaves the changelog untouched.

For later releases, add notes under `## Unreleased` in the [changelog](CHANGELOG.md). Commit and push your changes to `main`, then run the release script from a clean checkout.

```sh
script/release 0.1.1
```

`bun run release 0.1.1` does the same thing. The script updates the Bun, Tauri and Cargo versions and Cargo lockfile, dates the notes, commits, and tags the release. It pushes the commit and tag together to start GitHub Actions.

- Use `--dry-run` to preview the release notes without changing files or Git.
- Use `--no-push` to prepare the release locally and print the command to publish later.
- Use a version like `0.1.1-beta.1` for a prerelease outside the stable update feed.

Each tag builds a Windows x64 installer, Linux x64 and ARM64 packages (AppImage and Debian), and macOS Apple Silicon and Intel DMGs. GitHub Actions verifies the signatures of all seven update packages before publishing the downloads, `latest.json`, and `SHA256SUMS`.

For a test build, open **Actions → Release → Run workflow** and select any combination of the five targets. Manual runs upload the installers and any Mac debug symbols without publishing a release.

## Configure signing and distribution

Keep the existing updater signing key pair across app renames. Its filenames can stay the same. If no pair exists yet, generate one from the project root.

```sh
mkdir -p -m 700 keys
bun run tauri signer generate -w keys/hive.key
```

Git ignores `keys/`. Back up the private key and password securely outside the project. Installed copies trust the original key for future updates.

In **Settings → Secrets and variables → Actions** on GitHub, use repository secrets and variables. Set the variable `TAURI_SIGNING_PUBLIC_KEY` to the contents of `keys/hive.key.pub`. Set the secret `TAURI_SIGNING_PRIVATE_KEY` to the contents of `keys/hive.key` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` to its password if you used one. The workflow embeds only the public key in the app.

Hive needs a public release feed. By default, releases go to this repository. To keep the source private, set the variable `HIVE_RELEASE_REPO` to a separate public GitHub repository such as `owner/hive-releases`. Give it an initial commit and set the secret `HIVE_RELEASE_TOKEN` to a fine-grained token with **Contents** read and write access to that repository. This publishes the release notes and binaries there. Choose the destination before distributing the first build.

Apple signing is separate. Without Apple credentials, the workflow uses ad-hoc signing and Gatekeeper may block the app. To distribute a notarized app, configure these GitHub Actions secrets in Hive.

- For signing, set `MACOS_CERTIFICATE` to a base64-encoded Developer ID Application .p12 file and set `MACOS_CERTIFICATE_PASSWORD`. Optionally set `MACOS_SIGNING_IDENTITY` to select a certificate and `MACOS_PROVISIONING_PROFILE` to a base64-encoded profile.
- For notarization, also set `APPLE_NOTARIZATION_KEY` to the raw contents of the App Store Connect .p8 file, along with `APPLE_NOTARIZATION_KEY_ID`, `APPLE_NOTARIZATION_ISSUER_ID`, and `APPLE_NOTARIZATION_TEAM` (the Apple team ID).
