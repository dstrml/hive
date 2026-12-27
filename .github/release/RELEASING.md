# Releasing Roost

For a test build, open **Actions → Release → Run workflow** and select Apple Silicon, Intel, or both. Manual runs upload DMGs and debug symbols without publishing a release.

Before the first tagged release, generate a dedicated updater key pair once from the project root.

```sh
mkdir -p -m 700 keys
bun run tauri signer generate -w keys/roost.key
```

Git ignores `keys/`. Back up the private key and password securely outside the project. Installed copies trust the original key for future updates.

In **Settings → Secrets and variables → Actions** on GitHub, use repository secrets and variables. Set the variable `TAURI_SIGNING_PUBLIC_KEY` to the contents of `keys/roost.key.pub`. Set the secret `TAURI_SIGNING_PRIVATE_KEY` to the contents of `keys/roost.key` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` to its password if you used one. The workflow embeds only the public key in the app.

Roost needs a public release feed. By default, releases go to this repository. To keep the source private, set the variable `ROOST_RELEASE_REPO` to a separate public GitHub repository such as `owner/roost-releases`. Give it an initial commit and set the secret `ROOST_RELEASE_TOKEN` to a fine-grained token with **Contents** read and write access to that repository. This publishes the release notes and binaries there. Choose the destination before distributing the first build.

To publish, match the version in `package.json`, `src-tauri/tauri.conf.json`, and `src-tauri/Cargo.toml`. Update `src-tauri/Cargo.lock` and add a matching heading such as `## 0.1.0` to the [changelog](CHANGELOG.md). Push the matching tag, such as `v0.1.0`. The workflow publishes both DMGs, signed update archives, `latest.json`, and `SHA256SUMS`. Tags like `v0.1.0-beta.1` create prereleases outside the stable feed.

Apple signing is separate. Without Apple credentials, the workflow uses ad-hoc signing and Gatekeeper may block the app. To distribute a notarized app, configure these GitHub Actions secrets in Roost.

- For signing, set `MACOS_CERTIFICATE` to a base64-encoded Developer ID Application .p12 file and set `MACOS_CERTIFICATE_PASSWORD`. Optionally set `MACOS_SIGNING_IDENTITY` to select a certificate and `MACOS_PROVISIONING_PROFILE` to a base64-encoded profile.
- For notarization, also set `APPLE_NOTARIZATION_KEY` to the raw contents of the App Store Connect .p8 file, along with `APPLE_NOTARIZATION_KEY_ID`, `APPLE_NOTARIZATION_ISSUER_ID`, and `APPLE_NOTARIZATION_TEAM` (the Apple team ID).
