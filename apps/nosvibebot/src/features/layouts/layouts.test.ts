import { describe, expect, it } from 'vitest'
import { type LayoutData, addMissing, ago, cloneLayout, compareVersions, isVersion } from './layouts.ts'

describe('compareVersions', () => {
  it('compares the parts as numbers', () => {
    expect(compareVersions('0.9.3.3261', '0.9.3.999')).toBeGreaterThan(0)
    expect(compareVersions('0.9.3.999', '0.9.3.3261')).toBeLessThan(0)
    expect(compareVersions('1.0', '0.99.99.99')).toBeGreaterThan(0)
  })

  it('takes a missing part for zero', () => {
    expect(compareVersions('0.9.3', '0.9.3.0')).toBe(0)
    expect(compareVersions('0.9.3', '0.9.3.1')).toBeLessThan(0)
  })

  it('sorts the highest version first when asked to', () => {
    const versions = ['0.9.3.999', '0.9.4.1', '0.9.3.3261']
    expect(versions.sort((a, b) => compareVersions(b, a))).toEqual(['0.9.4.1', '0.9.3.3261', '0.9.3.999'])
  })
})

describe('isVersion', () => {
  it('takes one to four numbers', () => {
    for (const version of ['1', '0.9', '0.9.3', '0.9.3.3261']) expect(isVersion(version)).toBe(true)
  })

  it('refuses anything that could not name a file', () => {
    for (const text of ['', '0.9.3.3261.1', '0.9.', '.9', 'v0.9', '0.9.3-beta', '../0.9', '123456']) expect(isVersion(text)).toBe(false)
  })
})

describe('addMissing', () => {
  it('adds the entries a layout lacks and leaves the ones it has', () => {
    const data: LayoutData = { globals: { player: { pattern: 'aa bb', operand: 1 } } }
    const template: LayoutData = { globals: { player: {}, map: { note: 'the map' } }, fields: { hp: {} } }
    expect(addMissing(data, template)).toBe(2)
    expect(data).toEqual({ globals: { player: { pattern: 'aa bb', operand: 1 }, map: { note: 'the map' } }, fields: { hp: {} } })
  })

  it('adds copies: the template stays as it was', () => {
    const template: LayoutData = { functions: { walk: {} } }
    const data: LayoutData = {}
    addMissing(data, template)
    data.functions!.walk!.pattern = 'cc'
    expect(template).toEqual({ functions: { walk: {} } })
  })

  it('adds nothing to a layout that has everything', () => {
    const data: LayoutData = { constants: { speed: { value: 3 } } }
    expect(addMissing(cloneLayout(data), data)).toBe(0)
  })
})

describe('ago', () => {
  const now = 1_000_000
  it('says how long ago a moment was', () => {
    expect(ago(now - 10, now)).toBe('just now')
    expect(ago(now - 5 * 60, now)).toBe('5 min ago')
    expect(ago(now - 3 * 3600, now)).toBe('3 h ago')
    expect(ago(now - 4 * 86400, now)).toBe('4 d ago')
  })

  it('takes a moment yet to come for now', () => {
    expect(ago(now + 30, now)).toBe('just now')
  })
})
