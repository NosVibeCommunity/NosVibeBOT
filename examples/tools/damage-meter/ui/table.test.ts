import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import type { Row } from '../src/meter.ts'
import { BY_DAMAGE, duration, percent, perSecond, sortBy, sorted } from './table.ts'

const row = (id: number, name: string, change: Partial<Row> = {}): Row => ({
  id,
  name,
  isSelf: false,
  damage: 0,
  companionDamage: 0,
  hits: 0,
  criticals: 0,
  misses: 0,
  maxHit: 0,
  kills: 0,
  deaths: 0,
  ...change,
})

const names = (rows: Row[]) => rows.map((r) => r.name)

describe('the table of the damage meter', () => {
  const rows = [
    row(1, 'bravo', { damage: 100, companionDamage: 50, hits: 4, criticals: 1, deaths: 2 }),
    row(2, 'Alpha', { damage: 120, hits: 2, criticals: 2 }),
    row(3, 'charlie', { damage: 150, deaths: 2 }),
  ]

  it('puts the most damage first, pets and partner included, and equal ones by name', () => {
    assert.deepEqual(names(sorted(rows, BY_DAMAGE, 10_000)), ['bravo', 'charlie', 'Alpha'])
    assert.deepEqual(names(sorted(rows, { by: 'deaths', descending: true }, 0)), ['bravo', 'charlie', 'Alpha'])
    assert.deepEqual(names(sorted(rows, { by: 'criticals', descending: true }, 0)), ['Alpha', 'bravo', 'charlie'])
  })

  it('sorts names A to Z first, numbers most first, and turns round on a second click', () => {
    assert.deepEqual(sortBy(BY_DAMAGE, 'name'), { by: 'name', descending: false })
    assert.deepEqual(names(sorted(rows, sortBy(BY_DAMAGE, 'name'), 0)), ['Alpha', 'bravo', 'charlie'])
    assert.deepEqual(sortBy(BY_DAMAGE, 'damage'), { by: 'damage', descending: false })
    assert.deepEqual(sortBy(BY_DAMAGE, 'kills'), { by: 'kills', descending: true })
  })

  it('counts damage per second only once a second has passed', () => {
    assert.equal(perSecond(rows[0] as Row, 500), 0)
    assert.equal(perSecond(rows[0] as Row, 10_000), 15)
  })

  it('writes times and shares the way they are read', () => {
    assert.equal(duration(42_000), '0:42')
    assert.equal(duration(725_000), '12:05')
    assert.equal(duration(3_729_000), '1:02:09')
    assert.equal(percent(0.4123), '41%')
    assert.equal(percent(0.004), '0.4%')
    assert.equal(percent(0), '0%')
  })
})
