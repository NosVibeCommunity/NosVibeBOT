import { describe, expect, it } from 'vitest'
import type { MacroLogLine, MacrosView } from '../../protocol.ts'
import { applyMacros } from './useMacros.ts'

const line = (time: number) => ({ time, name: 'Heal', level: 'info', text: `line ${time}` }) as unknown as MacroLogLine
const view = (logs: MacroLogLine[]): MacrosView => ({ armed: [], runs: [], logs })

describe('applyMacros', () => {
  it('takes the log that comes with the first update', () => {
    const next = applyMacros(undefined, { type: 'macros', armed: [], runs: [], logs: [line(1), line(2)] })
    expect(next?.logs).toEqual([line(1), line(2)])
  })

  it('keeps its log when runs change without one', () => {
    const next = applyMacros(view([line(1)]), { type: 'macros', armed: [{ macroId: 'm' }] as MacrosView['armed'], runs: [] })
    expect(next).toEqual({ armed: [{ macroId: 'm' }], runs: [], logs: [line(1)] })
  })

  it('adds lines to the log as they come', () => {
    const next = applyMacros(view([line(1)]), { type: 'macro_log', lines: [line(2)] })
    expect(next?.logs).toEqual([line(1), line(2)])
  })

  it('starts a log for a client it knew nothing about', () => {
    expect(applyMacros(undefined, { type: 'macro_log', lines: [line(1)] })).toEqual(view([line(1)]))
  })

  it('keeps the last 300 lines', () => {
    const many = Array.from({ length: 300 }, (_, i) => line(i))
    const next = applyMacros(view(many), { type: 'macro_log', lines: [line(300), line(301)] })
    expect(next?.logs).toHaveLength(300)
    expect(next?.logs[0]).toEqual(line(2))
    expect(next?.logs.at(-1)).toEqual(line(301))
  })

  it('leaves what it knows alone when told about something else', () => {
    const known = view([line(1)])
    expect(applyMacros(known, { type: 'library' })).toBe(known)
  })
})
