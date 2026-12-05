// Runs a program given by a repo-relative path with the remaining arguments, and exits
// with its exit code. Lets package.json scripts launch built binaries without depending
// on the path syntax of the shell pnpm happens to use.
import { spawnSync } from 'node:child_process'
import { resolve } from 'node:path'

const [program, ...args] = process.argv.slice(2)
const result = spawnSync(resolve(program), args, { stdio: 'inherit' })
if (result.error) {
  console.error(result.error.message)
  process.exit(1)
}
process.exit(result.status ?? 1)
