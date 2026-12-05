import { describe, expect, it } from 'vitest'
import type { Packet } from '../../protocol.ts'
import { appended, besides, headerOf, withRule, withoutRule } from './packets.ts'

const packet = (seq: number) => ({ seq, direction: 'sent', text: `say ${seq}` }) as unknown as Packet

describe('appended', () => {
  it('adds packets after the ones it has', () => {
    const log = appended({ packets: [packet(1)], lost: 0 }, [packet(2), packet(3)], 0)
    expect(log.packets.map((p) => p.seq)).toEqual([1, 2, 3])
  })

  it('forgets the oldest once it holds too many', () => {
    const log = appended({ packets: [packet(1), packet(2)], lost: 0 }, [packet(3), packet(4)], 0, 3)
    expect(log.packets.map((p) => p.seq)).toEqual([2, 3, 4])
  })

  it('adds up what was lost on the way', () => {
    expect(appended(appended({ packets: [], lost: 0 }, [], 4), [packet(1)], 2).lost).toBe(6)
  })
})

describe('headerOf', () => {
  it('is the first word of a packet', () => {
    expect(headerOf('walk 12 34 0 11')).toBe('walk')
    expect(headerOf('pulse')).toBe('pulse')
    expect(headerOf('')).toBe('')
  })
})

describe('the lists of blocked packets', () => {
  const mv = { direction: 'received', header: 'mv' } as const
  const say = { direction: 'sent', header: 'say' } as const

  it('adds a rule once, and takes it away', () => {
    expect(withRule([mv], mv)).toEqual([mv])
    expect(withRule([mv], say)).toEqual([mv, say])
    expect(withoutRule([mv, say], mv)).toEqual([say])
  })

  it('makes each change to the one before, so that two quick ones both count', () => {
    // As a change of the packets config is: the second is made to what the first left, not to what was shown.
    const first = withRule([], mv)
    expect(withRule(first, say)).toEqual([mv, say])
  })

  it('tells what is dropped besides the lists it shows', () => {
    expect(besides([mv, say], [mv], [])).toEqual([say])
    expect(besides([mv], [], [mv])).toEqual([])
  })
})
