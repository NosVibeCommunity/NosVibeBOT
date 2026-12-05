// Makes the TypeScript types of the UI (apps/nosvibebot/src/generated) from the Rust types
// the UI and the runtime exchange, with ts-rs: every type that derives `ts_rs::TS` under
// the `ts` feature of its crate writes one file.
//
//   node scripts/gen-types.mjs           writes the folder anew
//   node scripts/gen-types.mjs --check   fails if the folder is not what the Rust types give
import { spawnSync } from 'node:child_process'
import { cpSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, relative, resolve } from 'node:path'

const CRATES = ['nosvibebot-game', 'nosvibebot-gamefiles', 'nosvibebot-configs', 'nosvibebot-plugin-api', 'nosvibebot-runtime']
const generated = resolve('apps/nosvibebot/src/generated')
const check = process.argv.includes('--check')
// The types are written somewhere else first (the environment wins over .cargo/config.toml),
// so that a build that fails leaves the folder as it was.
const out = mkdtempSync(join(tmpdir(), 'nosvibebot-types-'))

const args = [
  'test',
  ...CRATES.flatMap((name) => ['-p', name]),
  '--features',
  CRATES.map((name) => `${name}/ts`).join(','),
  'export_bindings',
]
const cargo = spawnSync('cargo', args, { stdio: 'inherit', env: { ...process.env, TS_RS_EXPORT_DIR: out } })
if (cargo.error) console.error(cargo.error.message)
if (cargo.status !== 0) {
  rmSync(out, { recursive: true, force: true })
  process.exit(cargo.status ?? 1)
}

/** The files of a folder, by their path in it, with the line endings of any system. */
function files(dir) {
  const found = new Map()
  for (const entry of readdirSync(dir, { withFileTypes: true, recursive: true })) {
    if (!entry.isFile()) continue
    const path = join(entry.parentPath, entry.name)
    found.set(relative(dir, path).replaceAll('\\', '/'), readFileSync(path, 'utf8').replaceAll('\r\n', '\n'))
  }
  return found
}

const want = files(out)
if (check) {
  const have = files(generated)
  rmSync(out, { recursive: true, force: true })
  const stale = [...new Set([...want.keys(), ...have.keys()])].filter((name) => want.get(name) !== have.get(name)).sort()
  if (stale.length > 0) {
    console.error(`apps/nosvibebot/src/generated is not what the Rust types give (run pnpm gen:types):\n  ${stale.join('\n  ')}`)
    process.exit(1)
  }
  console.log(`apps/nosvibebot/src/generated is up to date (${want.size} files).`)
} else {
  rmSync(generated, { recursive: true, force: true })
  cpSync(out, generated, { recursive: true })
  rmSync(out, { recursive: true, force: true })
  console.log(`Wrote ${want.size} files to apps/nosvibebot/src/generated.`)
}
