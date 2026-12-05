// What the table of the meter shows, and in which order: kept apart from the page so it can
// be tested on its own.

import type { Player } from '@nosvibebot/plugin-sdk'

/** One character's line, as ../src/meter.rs counts it. */
export interface Row {
  id: number
  name: string
  class?: Player['class']
  /** The icon of its portrait in the game's icon archive, as the game shows it. */
  portrait?: number
  isSelf: boolean
  /** What the character itself did, and what its pets and partner did. */
  damage: number
  companionDamage: number
  hits: number
  criticals: number
  misses: number
  maxHit: number
  kills: number
  deaths: number
}

/** The meter of one game client, as ../src/meter.rs tells it. */
export interface Snapshot {
  on: boolean
  /** How long it has counted since it was last reset. */
  elapsedMs: number
  rows: Row[]
}

export type Column = 'name' | 'damage' | 'dps' | 'hits' | 'criticals' | 'maxHit' | 'kills' | 'deaths'

export interface Sort {
  by: Column
  descending: boolean
}

export const BY_DAMAGE: Sort = { by: 'damage', descending: true }

/** Everything a character dealt, its pets and partner included. */
export const total = (row: Row) => row.damage + row.companionDamage

/** Damage per second over the time the meter counted. */
export const perSecond = (row: Row, elapsedMs: number) => (elapsedMs >= 1000 ? total(row) / (elapsedMs / 1000) : 0)

/** The share of its own hits that were critical, 0 to 1. */
export const criticalRate = (row: Row) => (row.hits > 0 ? row.criticals / row.hits : 0)

function valueOf(row: Row, column: Column, elapsedMs: number): number | string {
  switch (column) {
    case 'name':
      return row.name.toLowerCase()
    case 'damage':
      return total(row)
    case 'dps':
      return perSecond(row, elapsedMs)
    case 'criticals':
      return criticalRate(row)
    default:
      return row[column]
  }
}

/** The rows in the order of `sort`; equal ones by name. */
export function sorted(rows: readonly Row[], sort: Sort, elapsedMs: number): Row[] {
  const direction = sort.descending ? -1 : 1
  const byName = (a: Row, b: Row) => a.name.localeCompare(b.name)
  return [...rows].sort((a, b) => {
    const [x, y] = [valueOf(a, sort.by, elapsedMs), valueOf(b, sort.by, elapsedMs)]
    if (x === y) return byName(a, b)
    return (x < y ? -1 : 1) * direction
  })
}

/** What a click on a column's heading sorts by: the other way round if it already did, else most first (names A to Z). */
export const sortBy = (sort: Sort, by: Column): Sort =>
  sort.by === by ? { by, descending: !sort.descending } : { by, descending: by !== 'name' }

const whole = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 })
const short = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 })

/** 12,345 */
export const amount = (value: number) => whole.format(value)

/** 12.3K, 4.5M */
export const shortAmount = (value: number) => short.format(value)

/** 0:42, 12:05, 1:02:09 */
export function duration(ms: number): string {
  const seconds = Math.floor(ms / 1000)
  const [h, m, s] = [Math.floor(seconds / 3600), Math.floor((seconds % 3600) / 60), seconds % 60]
  const two = (n: number) => String(n).padStart(2, '0')
  return h > 0 ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`
}

/** 41%, 0.4% */
export const percent = (share: number) => `${share >= 0.1 || share === 0 ? Math.round(share * 100) : (share * 100).toFixed(1)}%`
