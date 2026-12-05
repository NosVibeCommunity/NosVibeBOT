import { describe, expect, it } from 'vitest'
import type { Config, Loadout, OwnedConfig } from '../../protocol.ts'
import { CONFIG_KINDS, emptyBody, idsOf, merged, Pending, plain, sameConfig } from './library.ts'

const config = (id: string, name = id, extra: object = {}) =>
  ({ nosvibebot: 1, id, name, updatedAt: 1, ...emptyBody('skills'), ...extra }) as unknown as OwnedConfig

describe('merged', () => {
  it('takes the collection as it was read when nothing was edited here', () => {
    const read = [config('a', 'new name'), config('b')]
    expect(merged([config('a', 'old name')], read, () => false)).toEqual(read)
  })

  it('keeps what was edited here and not taken yet', () => {
    const mine = config('a', 'my edit')
    const result = merged([mine, config('b', 'stale')], [config('a', 'theirs'), config('b', 'fresh')], (id) => id === 'a')
    expect(result.find((c) => c.id === 'a')).toBe(mine)
    expect(result.find((c) => c.id === 'b')?.name).toBe('fresh')
    expect(result).toHaveLength(2)
  })

  it('drops what is gone from the collection, and takes what is new in it', () => {
    const result = merged([config('gone')], [config('new')], () => false)
    expect(result.map((c) => c.id)).toEqual(['new'])
  })

  it('reads a collection for the first time', () => {
    expect(merged(undefined, [config('a')], () => true)).toEqual([config('a')])
  })
})

describe('Pending', () => {
  it('has a config from its edit until the runtime took that edit', () => {
    const pending = new Pending()
    expect(pending.has('a')).toBe(false)
    const edit = pending.edit('a')
    expect(pending.has('a')).toBe(true)
    expect([...pending.all()]).toEqual(['a'])
    pending.took('a', edit)
    expect(pending.has('a')).toBe(false)
    expect(pending.all().size).toBe(0)
  })

  it('keeps a config that was edited again while its save was on its way', () => {
    const pending = new Pending()
    const sent = pending.edit('a')
    pending.edit('a')
    pending.took('a', sent)
    expect(pending.has('a')).toBe(true)
    pending.took('a', pending.last('a'))
    expect(pending.has('a')).toBe(false)
  })

  it('is not settled by an older save that is answered after a newer one', () => {
    const pending = new Pending()
    const first = pending.edit('a')
    const second = pending.edit('a')
    pending.took('a', second)
    pending.took('a', first)
    pending.edit('a')
    expect(pending.has('a')).toBe(true)
  })

  it('keeps what was being saved when the collection was read, whichever is answered first', () => {
    // The page as the store keeps it: an edit is sent, the collection is asked for
    // meanwhile, the save is answered, and then the collection as it was before the save.
    const pending = new Pending()
    const mine = config('a', 'my edit')
    const edit = pending.edit('a')
    const before = pending.all()
    pending.took('a', edit)
    const result = merged([mine], [config('a', 'before my edit')], (id) => before.has(id) || pending.has(id))
    expect(result).toEqual([mine])
  })

  it('forgets a config that is gone', () => {
    const pending = new Pending()
    pending.edit('a')
    pending.forget('a')
    expect(pending.has('a')).toBe(false)
  })
})

describe('plain', () => {
  it('leaves out what only the collection knows, and an empty description', () => {
    const made = plain(config('a', 'A', { description: '', updatedAt: 5, owner: 'me' }) as Config)
    expect(Object.keys(made).sort()).toEqual(['config', 'id', 'kind', 'name', 'nosvibebot'])
  })

  it('keeps a description that says something', () => {
    expect(plain(config('a', 'A', { description: 'For the swamp' }) as Config)).toHaveProperty('description', 'For the swamp')
  })
})

describe('sameConfig', () => {
  it('does not mind the order of keys, or what only the collection knows', () => {
    const a = { nosvibebot: 1, id: 'a', name: 'A', kind: 'packets', config: { blocked: [] }, updatedAt: 1 } as unknown as Config
    const b = { config: { blocked: [] }, kind: 'packets', name: 'A', id: 'a', nosvibebot: 1, updatedAt: 9 } as unknown as Config
    expect(sameConfig(a, b)).toBe(true)
  })

  it('tells configs apart that say something else', () => {
    expect(sameConfig(config('a', 'A') as Config, config('a', 'B') as Config)).toBe(false)
  })
})

describe('idsOf', () => {
  it('lists every config a loadout names', () => {
    const loadout: Loadout = { combat: 'c', items: 'i', routes: ['r1', 'r2'], macros: ['m'] }
    expect(idsOf(loadout).sort()).toEqual(['c', 'i', 'm', 'r1', 'r2'])
    expect(idsOf({ routes: [] })).toEqual([])
  })
})

describe('emptyBody', () => {
  it('makes a config of every kind', () => {
    for (const kind of CONFIG_KINDS) expect(emptyBody(kind).kind).toBe(kind)
  })

  it('makes a route the route of a map', () => {
    expect(emptyBody('route', { id: 7, name: 'Meadow' })).toMatchObject({ config: { mapId: 7, mapName: 'Meadow', points: [] } })
  })
})
