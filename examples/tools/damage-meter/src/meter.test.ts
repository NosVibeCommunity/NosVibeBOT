import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import { Meter, type Row, read } from './meter.ts'

function meter(packets: string[]): Meter {
  const meter = new Meter({ id: 7, name: 'Hero', class: 'archer', portraitIcon: 32_120 })
  meter.switch(true)
  for (const packet of packets) {
    const event = read(packet)
    assert.ok(event, `cannot read ${packet}`)
    meter.take(event)
  }
  return meter
}

const row = (meter: Meter, id: number): Row => {
  const found = meter.snapshot().rows.find((r) => r.id === id)
  assert.ok(found, `no row of ${id}`)
  return found
}

describe('the damage meter', () => {
  it('reads a hit as the server builds it', () => {
    assert.deepEqual(read('su 1 7 3 2093 220 4 11 4211 0 0 1 82 1520 3 0 9120 11120'), {
      kind: 'hit',
      caster: { type: 1, id: 7 },
      target: { type: 3, id: 2093 },
      alive: true,
      damage: 1520,
      landed: 'critical',
    })
    // A buff on oneself: no damage meant.
    assert.deepEqual(read('su 1 7 1 7 821 30 -1 0 0 0 1 100 0 -1 0'), {
      kind: 'hit',
      caster: { type: 1, id: 7 },
      target: { type: 1, id: 7 },
      alive: true,
      damage: 0,
      landed: 'not',
    })
    assert.deepEqual(read('in 1 Somebody - 42 30 40 2 0 0 0 1'), { kind: 'player', id: 42, name: 'Somebody' })
    assert.deepEqual(read('in 2 317 900 10 10 2 100 100 0 0 1 42 3 -1'), { kind: 'npc', id: 900, owner: 42 })
    assert.deepEqual(read('in 2 317 901 10 10 2 100 100 0 0 0 -1 3 -1'), { kind: 'npc', id: 901 })
    assert.deepEqual(read('die 1 42 1 42'), { kind: 'died', who: { type: 1, id: 42 } })
    assert.deepEqual(read('revive 1 42 0'), { kind: 'revived', id: 42 })
    assert.equal(read('dm 3 2093 400 1'), undefined)
    assert.equal(read('su 1 7'), undefined, 'cut short')
  })

  it('counts damage, hits, criticals, misses and the largest hit per character', () => {
    const counted = meter([
      'in 1 Other - 42 30 40 2',
      'su 1 7 3 1 220 4 11 4211 0 0 1 90 1000 0 0',
      'su 1 7 3 1 220 4 11 4211 0 0 1 70 2500 3 0',
      'su 1 7 3 1 220 4 11 4211 0 0 1 70 0 1 0',
      'su 1 42 3 2 220 4 11 4211 0 0 1 70 300 5 0',
      // A monster's hit on a character is nobody's damage.
      'su 3 1 1 7 0 0 0 0 0 0 1 95 200 0 0',
    ])
    const hero = row(counted, 7)
    assert.deepEqual(
      [hero.damage, hero.hits, hero.criticals, hero.misses, hero.maxHit, hero.class, hero.portrait, hero.isSelf],
      [3500, 2, 1, 1, 2500, 'archer', 32_120, true],
    )
    const other = row(counted, 42)
    assert.deepEqual([other.name, other.damage, other.hits], ['Other', 300, 1])
    assert.deepEqual(
      counted.snapshot().rows.map((r) => r.id),
      [7, 42],
      'the most damage first',
    )
  })

  it('counts a pet or partner for its owner', () => {
    const counted = meter([
      'in 2 317 900 10 10 2 100 100 0 0 1 7 3 -1',
      'su 2 900 3 1 0 0 0 0 0 0 1 90 400 0 0',
      // An NPC that is nobody's.
      'in 2 318 901 10 10 2 100 100 0 0 0 -1 3 -1',
      'su 2 901 3 1 0 0 0 0 0 0 1 90 999 0 0',
    ])
    const hero = row(counted, 7)
    assert.deepEqual([hero.damage, hero.companionDamage, hero.hits], [0, 400, 0])
    assert.equal(counted.snapshot().rows.length, 1)
    const unknown = read('su 2 950 3 1 0 0 0 0 0 0 1 90 1 0 0')
    assert.ok(unknown && counted.isStranger(unknown), 'the map is looked at for who it is')
    counted.learn([{ type: 'npc', id: 950, ownerId: 7, isPartner: true }])
    counted.take(unknown)
    assert.equal(row(counted, 7).companionDamage, 401)
  })

  it('counts a kill once per life of the monster', () => {
    const counted = meter([
      'su 1 7 3 1 220 4 11 4211 0 0 0 0 1000 0 0',
      // Another hit in the same moment, after it died.
      'su 1 7 3 1 220 4 11 4211 0 0 0 0 1000 5 0',
      // It respawns with the same id, and dies again.
      'in 3 333 1 10 10 2',
      'su 1 7 3 1 220 4 11 4211 0 0 0 0 1000 0 0',
    ])
    assert.equal(row(counted, 7).kills, 2)
  })

  it('counts a death once until the character lives again', () => {
    const counted = meter([
      'su 3 1 1 42 0 0 0 0 0 0 0 0 5000 0 0',
      'die 1 42 1 42',
      'revive 1 42 0',
      'su 3 1 1 42 0 0 0 0 0 0 0 0 5000 0 0',
    ])
    const other = row(counted, 42)
    assert.deepEqual([other.deaths, other.damage, other.name], [2, 0, '#42'])
    assert.ok(counted.hasUnknown)
  })

  it('looks up somebody who came while it counted until their portrait is known', () => {
    const counted = meter(['in 1 Other - 42 30 40 2', 'su 1 42 3 1 220 4 11 4211 0 0 1 90 1000 0 0'])
    // Named by the packet, but how it looks is not in it.
    assert.ok(counted.hasUnknown)
    counted.learn([{ type: 'player', id: 42, name: 'Other', class: 'magician', portraitIcon: 32_140 }])
    assert.deepEqual([row(counted, 42).portrait, row(counted, 42).class], [32_140, 'magician'])
    assert.ok(!counted.hasUnknown)
  })

  it('forgets the counts on a reset, but not who is who, and counts time only while on', () => {
    let now = 1000
    const counted = new Meter({ id: 7, name: 'Hero' }, () => now)
    counted.switch(true)
    counted.take(read('in 1 Other - 42 30 40 2')!)
    counted.take(read('su 1 42 3 1 220 4 11 4211 0 0 1 90 1000 0 0')!)
    now += 5000
    assert.equal(counted.snapshot().elapsedMs, 5000)
    counted.switch(false)
    now += 60_000
    assert.deepEqual([counted.snapshot().elapsedMs, counted.snapshot().on], [5000, false])
    counted.reset()
    assert.deepEqual(counted.snapshot(), { on: false, elapsedMs: 0, rows: [] })
    counted.take(read('su 1 42 3 1 220 4 11 4211 0 0 1 90 10 0 0')!)
    assert.equal(row(counted, 42).name, 'Other')
  })
})
