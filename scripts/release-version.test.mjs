// node --test scripts/
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { nextRelease } from './release-version.mjs'

const floor = [0, 1, 0]

test('the first releases start from the version of Cargo.toml', () => {
  assert.equal(nextRelease('main', 'minor', floor, []).version, '0.1.0')
  assert.equal(nextRelease('dev', 'patch', floor, []).version, '0.1.0-dev.1')
  assert.equal(nextRelease('dev', 'patch', floor, ['v0.1.0-dev.1', 'v0.1.0-dev.2']).version, '0.1.0-dev.3')
})

test('a stable release bumps the last stable one', () => {
  const tags = ['v0.1.0', 'v0.1.1', 'v0.1.2-dev.4']
  assert.deepEqual(nextRelease('main', 'patch', floor, tags), {
    version: '0.1.2',
    tag: 'v0.1.2',
    channel: 'stable',
    prerelease: false,
    previous: 'v0.1.1',
  })
  assert.equal(nextRelease('main', 'minor', floor, tags).version, '0.2.0')
  assert.equal(nextRelease('main', 'major', floor, tags).version, '1.0.0')
})

test('a dev release is a pre-release of the next stable one, counted up', () => {
  const tags = ['v0.1.0', 'v0.1.1-dev.1', 'v0.1.1-dev.2', 'v0.1.1-dev.10', 'v0.1.0-dev.7']
  assert.deepEqual(nextRelease('dev', 'major', floor, tags), {
    version: '0.1.1-dev.11',
    tag: 'v0.1.1-dev.11',
    channel: 'dev',
    prerelease: true,
    previous: 'v0.1.1-dev.10',
  })
  // After a stable release, dev counts from 1 again for the version after it.
  assert.equal(nextRelease('dev', 'patch', floor, [...tags, 'v0.1.1']).version, '0.1.2-dev.1')
})

test('Cargo.toml is the lowest a version can be', () => {
  assert.equal(nextRelease('main', 'patch', [0, 3, 0], ['v0.1.4']).version, '0.3.0')
  assert.equal(nextRelease('dev', 'patch', [0, 3, 0], ['v0.1.4']).version, '0.3.0-dev.1')
})

test('only main and dev make releases', () => {
  assert.throws(() => nextRelease('feature/x', 'patch', floor, []), /main \(stable\) or dev/)
  assert.throws(() => nextRelease('main', 'huge', floor, ['v0.1.0']), /patch, minor or major/)
})
