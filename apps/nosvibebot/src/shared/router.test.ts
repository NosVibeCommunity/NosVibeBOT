import { describe, expect, it } from 'vitest'
import { hrefOf, parseRoute } from './router.ts'

describe('parseRoute', () => {
  it('splits the hash into the parts of a route', () => {
    expect(parseRoute('#layouts/0.9.3.3261')).toEqual(['layouts', '0.9.3.3261'])
    expect(parseRoute('#party')).toEqual(['party'])
  })

  it('is empty for no hash, and skips empty parts', () => {
    expect(parseRoute('')).toEqual([])
    expect(parseRoute('#')).toEqual([])
    expect(parseRoute('#party//packets/')).toEqual(['party', 'packets'])
  })

  it('takes a part that is not encoded as it is written', () => {
    expect(parseRoute('#party/100%')).toEqual(['party', '100%'])
  })
})

describe('hrefOf', () => {
  it('is read back as the route it was made from', () => {
    for (const route of [['party'], ['party', 'client 1/2', 'packets'], ['layouts', '0.9.3.3261'], ['configs', 'ż#?%']]) {
      expect(parseRoute(hrefOf(route))).toEqual(route)
    }
  })
})
