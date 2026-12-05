import { describe, expect, it } from 'vitest'
import { MACRO_API, type MacroCharacter, type Step } from '../../protocol.ts'
import { DEFAULT_HELP, characterKey, emptyMacro, flatten, freshName, newCharacter, sizeOf, upgradeMacro } from './model.ts'

describe('characterKey', () => {
  it('is the name in lowercase, with `_` for what is not a letter or digit', () => {
    expect(characterKey('Healer')).toBe('healer')
    expect(characterKey('  Main  Tank ')).toBe('main_tank')
    expect(characterKey('Łucznik #2')).toBe('ucznik_2')
  })

  it('does not start with a digit or a `_`, nor end with one', () => {
    expect(characterKey('2nd archer')).toBe('nd_archer')
    expect(characterKey('__x__')).toBe('x')
  })

  it('is at most 24 characters, without a `_` left at the end', () => {
    expect(characterKey('a'.repeat(40))).toBe('a'.repeat(24))
    expect(characterKey(`${'a'.repeat(23)} b`)).toBe('a'.repeat(23))
  })

  it('stands for a name that says nothing', () => {
    expect(characterKey('')).toBe('character')
    expect(characterKey('!!! 123')).toBe('character')
  })

  it('steps aside for the words of a script', () => {
    expect(characterKey('All')).toBe('all_')
    expect(characterKey('self')).toBe('self_')
  })
})

describe('freshName', () => {
  it('names one more character as none of the others is named', () => {
    expect(freshName([])).toBe('Character 1')
    expect(freshName([newCharacter('Character 2')])).toBe('Character 3')
    expect(freshName([newCharacter('Tank'), newCharacter('character 3')])).toBe('Character 4')
  })
})

describe('upgradeMacro', () => {
  it('fills in what a macro leaves unsaid', () => {
    const character = { name: 'Tank', program: { type: 'steps', steps: [] } } as unknown as MacroCharacter
    expect(upgradeMacro({ characters: [character] })).toEqual({
      api: MACRO_API,
      trigger: { type: 'manual' },
      characters: [{ ...character, bot: DEFAULT_HELP }],
    })
  })

  it('gives a macro saved before macros had characters one character', () => {
    const program = { type: 'steps' as const, steps: [] }
    const upgraded = upgradeMacro({ api: 1, trigger: { type: 'manual' }, program, bot: { combat: 'c' }, control: 'alongside' })
    expect(upgraded.characters).toHaveLength(1)
    expect(upgraded.characters[0]).toMatchObject({
      name: 'Character',
      program,
      configs: { combat: 'c' },
      bot: { items: true, fight: true, pickUp: true, route: true },
    })
  })

  it('leaves a macro of today as it is', () => {
    const macro = emptyMacro()
    expect(upgradeMacro(macro)).toEqual(macro)
  })
})

describe('flatten', () => {
  it('lists a step before the steps inside it, and counts them all', () => {
    const inner = { type: 'wait', ms: 100 } as unknown as Step
    const other = { type: 'wait', ms: 200 } as unknown as Step
    const outer = { type: 'repeat', times: 2, steps: [inner] } as unknown as Step
    const all = flatten([outer, other])
    expect(all.indexOf(outer)).toBeLessThan(all.indexOf(inner))
    expect(all).toHaveLength(3)
    expect(sizeOf(outer)).toBe(2)
    expect(sizeOf(other)).toBe(1)
  })
})
