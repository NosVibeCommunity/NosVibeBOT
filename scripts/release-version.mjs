// The version of the next release, from the tags of the repository (.github/workflows/release.yml).
//
//   node scripts/release-version.mjs <main|dev> [patch|minor|major]   prints the release, as JSON
//   node scripts/release-version.mjs --write <version>                 puts the version in Cargo.toml
//
// Stable releases are cut from `main`: `X.Y.Z`, the last stable one bumped. Dev releases are
// cut from `dev`: `X.Y.Z-dev.N`, a pre-release of the next stable one (the last stable one with
// its patch bumped), counted up from the last dev release of that version. The tags are the
// record of the versions; the version in Cargo.toml is where they start (no stable release
// yet: the first stable release is that version, and the first dev ones are pre-releases of
// it) and the lowest they can be.
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'

const CHANNELS = { main: 'stable', dev: 'dev' }

/** `[major, minor, patch]` of `X.Y.Z`; undefined for anything else. */
function parse(text) {
  const match = /^(\d+)\.(\d+)\.(\d+)$/.exec(text)
  return match ? match.slice(1, 4).map(Number) : undefined
}

const format = (version) => version.join('.')
const compare = (a, b) => a[0] - b[0] || a[1] - b[1] || a[2] - b[2]
const larger = (a, b) => (compare(a, b) >= 0 ? a : b)

function bumped([major, minor, patch], bump) {
  if (bump === 'major') return [major + 1, 0, 0]
  if (bump === 'minor') return [major, minor + 1, 0]
  if (bump === 'patch') return [major, minor, patch + 1]
  throw new Error(`the bump is patch, minor or major, not '${bump}'`)
}

/** The version in the `[workspace.package]` of Cargo.toml. */
function workspaceVersion(toml) {
  const section = toml.split('[workspace.package]')[1]?.split(/^\[/m)[0] ?? ''
  const version = parse(/^version = "([^"]+)"/m.exec(section)?.[1] ?? '')
  if (!version) throw new Error('Cargo.toml has no version X.Y.Z under [workspace.package]')
  return version
}

/**
 * The next release on a branch, given the version of Cargo.toml and the tags there are.
 * Exported for the tests (scripts/release-version.test.mjs).
 */
export function nextRelease(branch, bump, floor, tags) {
  const channel = CHANNELS[branch]
  if (!channel) throw new Error(`releases are made from main (stable) or dev (dev), not from '${branch}'`)
  const stable = tags
    .map((tag) => parse(tag.replace(/^v/, '')))
    .filter(Boolean)
    .sort(compare)
    .at(-1)

  let version
  if (channel === 'stable') {
    version = format(stable ? larger(bumped(stable, bump), floor) : floor)
  } else {
    const next = format(stable ? larger(bumped(stable, 'patch'), floor) : floor)
    const counted = tags
      .map((tag) => new RegExp(`^v${next.replaceAll('.', '\\.')}-dev\\.(\\d+)$`).exec(tag)?.[1])
      .filter(Boolean)
      .map(Number)
    version = `${next}-dev.${Math.max(0, ...counted) + 1}`
  }
  const tag = `v${version}`
  // The last release of the same channel: what the release notes count the commits from.
  const sameChannel = tags.filter((t) => (channel === 'stable' ? parse(t.replace(/^v/, '')) : /-dev\.\d+$/.test(t)))
  const previous = sameChannel.sort((a, b) => a.localeCompare(b, 'en', { numeric: true })).at(-1)
  return { version, tag, channel, prerelease: channel === 'dev', previous: previous ?? '' }
}

function main(args) {
  if (args[0] === '--write') {
    const version = args[1]
    if (!/^\d+\.\d+\.\d+(-dev\.\d+)?$/.test(version ?? '')) throw new Error(`'${version}' is not a version of NosVibeBOT`)
    const toml = readFileSync('Cargo.toml', 'utf8')
    const [before, after] = toml.split('[workspace.package]')
    const written = `${before}[workspace.package]${after.replace(/^version = "[^"]+"/m, `version = "${version}"`)}`
    if (!written.split('[workspace.package]')[1].includes(`version = "${version}"`)) throw new Error('the version was not written')
    writeFileSync('Cargo.toml', written)
    console.log(`Cargo.toml: version ${version}`)
    return
  }
  const [branch, bump = 'patch'] = args
  const tags = execFileSync('git', ['tag', '--list', 'v*'], { encoding: 'utf8' }).split('\n').filter(Boolean)
  const release = nextRelease(branch, bump, workspaceVersion(readFileSync('Cargo.toml', 'utf8')), tags)
  if (tags.includes(release.tag)) throw new Error(`${release.tag} exists already`)
  console.log(JSON.stringify(release))
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    main(process.argv.slice(2))
  } catch (e) {
    console.error(e.message)
    process.exit(1)
  }
}
