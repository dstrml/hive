import { appendFileSync, readFileSync, writeFileSync } from "node:fs"

const { GITHUB_EVENT_NAME, GITHUB_REF_NAME, GITHUB_REPOSITORY, GITHUB_OUTPUT, BUILD_ARM, BUILD_INTEL } = Bun.env
const tagged = GITHUB_EVENT_NAME === "push"
const architectures = []
if (tagged || BUILD_ARM === "true") architectures.push("aarch64")
if (tagged || BUILD_INTEL === "true") architectures.push("x86_64")
if (!architectures.length) throw new Error("Select at least one Mac architecture.")

if (tagged) {
  const tag = GITHUB_REF_NAME ?? ""
  const version = tag.slice(1)
  if (!/^v\d+\.\d+\.\d+(?:-[\w.-]+)?$/.test(tag)) throw new Error("Expected a version tag such as v0.1.0.")
  const read = (path: string) => readFileSync(path, "utf8")
  const versions = {
    "package.json": JSON.parse(read("package.json")).version,
    "src-tauri/tauri.conf.json": JSON.parse(read("src-tauri/tauri.conf.json")).version,
    "src-tauri/Cargo.toml": Bun.TOML.parse(read("src-tauri/Cargo.toml")).package.version,
  }
  for (const [file, value] of Object.entries(versions)) {
    if (value !== version) throw new Error(`${tag} does not match ${file} version ${value}.`)
  }

  const sections = read(".github/release/CHANGELOG.md").split(/^##\s+/m)
  const section = sections.find((s) => s.split(/\s/, 1)[0] === version)
  const changes = section?.split("\n").slice(1).join("\n").trim()
  if (!changes) throw new Error(`Add release notes under ## ${version} in .github/release/CHANGELOG.md.`)

  const tags = Bun.spawnSync(["git", "tag", "--list", "v*", "--sort=-version:refname"])
  if (!tags.success) throw new Error(tags.stderr.toString())
  const versionsByTag = tags.stdout.toString().trim().split("\n")
  const previous = versionsByTag.slice(versionsByTag.indexOf(tag) + 1).find((t) => /^v\d+\.\d+\.\d+$/.test(t))
  const body = [read(".github/release/body.md").trim(), "## What's new", changes]
  if (previous && Bun.env.RELEASE_REPO === GITHUB_REPOSITORY) {
    body.push(`[Full changelog](https://github.com/${GITHUB_REPOSITORY}/compare/${previous}...${tag})`)
  }
  writeFileSync("release-notes.md", body.join("\n\n") + "\n")
}

if (!GITHUB_OUTPUT) throw new Error("Missing GITHUB_OUTPUT.")
appendFileSync(GITHUB_OUTPUT, `architectures=${JSON.stringify(architectures)}\n`)
