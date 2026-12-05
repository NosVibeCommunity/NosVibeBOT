import { describe, expect, it } from 'vitest'
import type { Entity } from '../../protocol.ts'
import { applyChanges } from './entities.ts'

const monster = (id: number, x: number, y: number) => ({ type: 'monster', id, position: { x, y }, direction: 0 }) as unknown as Entity
const item = (id: number, x: number, y: number) => ({ type: 'item', id, position: { x, y } }) as unknown as Entity

describe('applyChanges', () => {
  it('removes, replaces and adds entities', () => {
    const before = [monster(1, 0, 0), monster(2, 5, 5)]
    const after = applyChanges(before, { removed: [{ type: 'monster', id: 1 }], updated: [monster(2, 6, 6), item(1, 3, 3)] })
    expect(after).toEqual([monster(2, 6, 6), item(1, 3, 3)])
  })

  it('tells a monster and an item with the same id apart', () => {
    const after = applyChanges([monster(1, 0, 0), item(1, 9, 9)], { removed: [{ type: 'item', id: 1 }] })
    expect(after).toEqual([monster(1, 0, 0)])
  })

  it('moves what it knows and turns what can turn', () => {
    const after = applyChanges([monster(1, 0, 0), item(2, 1, 1)], {
      moved: [
        { type: 'monster', id: 1, x: 4, y: 2, direction: 3 },
        { type: 'item', id: 2, x: 7, y: 7, direction: 3 },
      ],
    })
    expect(after[0]).toMatchObject({ position: { x: 4, y: 2 }, direction: 3 })
    expect(after[1]).toEqual(item(2, 7, 7))
  })

  it('keeps the direction of what moved without turning', () => {
    const [moved] = applyChanges([monster(1, 0, 0)], { moved: [{ type: 'monster', id: 1, x: 1, y: 0 }] })
    expect(moved).toMatchObject({ position: { x: 1, y: 0 }, direction: 0 })
  })

  it('ignores a move of something it never heard of', () => {
    expect(applyChanges([], { moved: [{ type: 'monster', id: 7, x: 1, y: 1 }] })).toEqual([])
  })

  it('leaves what it was given as it was', () => {
    const before = [monster(1, 0, 0)]
    applyChanges(before, { moved: [{ type: 'monster', id: 1, x: 9, y: 9 }] })
    expect(before).toEqual([monster(1, 0, 0)])
  })
})
