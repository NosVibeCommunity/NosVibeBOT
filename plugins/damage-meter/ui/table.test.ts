import { describe, expect, it } from 'vitest'
import { BY_DAMAGE, type Row, duration, percent, perSecond, sortBy, sorted } from './table.ts'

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
    expect(names(sorted(rows, BY_DAMAGE, 10_000))).toEqual(['bravo', 'charlie', 'Alpha'])
    expect(names(sorted(rows, { by: 'deaths', descending: true }, 0))).toEqual(['bravo', 'charlie', 'Alpha'])
    expect(names(sorted(rows, { by: 'criticals', descending: true }, 0))).toEqual(['Alpha', 'bravo', 'charlie'])
  })

  it('sorts names A to Z first, numbers most first, and turns round on a second click', () => {
    expect(sortBy(BY_DAMAGE, 'name')).toEqual({ by: 'name', descending: false })
    expect(names(sorted(rows, sortBy(BY_DAMAGE, 'name'), 0))).toEqual(['Alpha', 'bravo', 'charlie'])
    expect(sortBy(BY_DAMAGE, 'damage')).toEqual({ by: 'damage', descending: false })
    expect(sortBy(BY_DAMAGE, 'kills')).toEqual({ by: 'kills', descending: true })
  })

  it('counts damage per second only once a second has passed', () => {
    expect(perSecond(rows[0] as Row, 500)).toBe(0)
    expect(perSecond(rows[0] as Row, 10_000)).toBe(15)
  })

  it('writes times and shares the way they are read', () => {
    expect(duration(42_000)).toBe('0:42')
    expect(duration(725_000)).toBe('12:05')
    expect(duration(3_729_000)).toBe('1:02:09')
    expect(percent(0.4123)).toBe('41%')
    expect(percent(0.004)).toBe('0.4%')
    expect(percent(0)).toBe('0%')
  })
})
