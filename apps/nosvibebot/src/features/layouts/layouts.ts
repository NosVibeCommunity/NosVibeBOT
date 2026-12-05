// The layouts of the game client: what NosVibeBOT needs to know about one version of the game
// executable to read and drive it. Each is a `.json` file in the folder `layouts` of
// NosVibeBOT's data folder, named after the version; the player can edit them here or by
// hand, and add one when the game is updated. Checking one against a game executable is
// done by the runtime (crates/runtime/src/runtime/layout_editor.rs). The format of a layout is
// described in apps/dll/src/game/layout/spec.hpp.

import { commands } from '../../bridge/commands.ts'

export const SECTIONS = ['globals', 'functions', 'classes', 'fields', 'constants'] as const
export type Section = (typeof SECTIONS)[number]

export const SECTION_LABEL: Record<Section, string> = {
  globals: 'Globals',
  functions: 'Functions',
  classes: 'Classes',
  fields: 'Fields',
  constants: 'Constants',
}

/** What a check calls the entries of each section. */
export const CHECK_KIND: Record<Section, string> = {
  globals: 'global',
  functions: 'function',
  classes: 'class',
  fields: 'field',
  constants: 'constant',
}

/**
 * One entry of a layout. Globals have `pattern` and `operand`, functions `pattern`, classes
 * `name` and `size`, fields `offset`, constants `value`. Numbers may be strings ("0x1f8").
 */
export interface Entry {
  pattern?: string
  operand?: number | string
  name?: string
  size?: number | string
  offset?: number | string
  value?: number | string
  /** Where in the game it comes from; for people only, the game client is never told. */
  note?: string
  [other: string]: unknown
}

export type LayoutData = Partial<Record<Section, Record<string, Entry>>> & Record<string, unknown>

/** A layout file, without what it says. */
export interface LayoutSummary {
  gameVersion: string
  /** When the file was last written, in Unix seconds. */
  updatedAt: number
  counts: Record<Section, number>
  /** Why the file cannot be used, if it cannot. */
  problem?: string
}

export const layoutsApi = {
  /** The layout files, the highest version first, and the folder they are in. */
  list: async () => {
    const result = await commands.layouts()
    const layouts = (result.layouts as LayoutSummary[]).sort((a, b) => compareVersions(b.gameVersion, a.gameVersion))
    return { folder: result.folder, layouts }
  },
  get: (version: string) => commands.layout(version) as Promise<LayoutData>,
  save: (version: string, data: LayoutData) => commands.saveLayout(version, data),
  remove: (version: string) => commands.removeLayout(version),
  /** A layout with every entry this NosVibeBOT needs and no values. */
  template: () => commands.layoutTemplate() as Promise<LayoutData>,
}

/** Game versions as numbers, for sorting: `0.9.3.3261` after `0.9.3.999`. */
export function compareVersions(a: string, b: string): number {
  const pa = a.split('.').map(Number)
  const pb = b.split('.').map(Number)
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0)
    if (d !== 0) return d
  }
  return 0
}

export const isVersion = (text: string) => /^\d{1,5}(\.\d{1,5}){0,3}$/.test(text)

/** The layout without its values, as an editable copy of the draft. */
export const cloneLayout = (data: LayoutData): LayoutData => JSON.parse(JSON.stringify(data)) as LayoutData

/** Adds the entries of `template` that `data` lacks; returns how many. */
export function addMissing(data: LayoutData, template: LayoutData): number {
  let added = 0
  for (const section of SECTIONS) {
    const entries = template[section]
    if (!entries) continue
    const target = (data[section] ??= {})
    for (const [name, entry] of Object.entries(entries)) {
      if (!(name in target)) {
        target[name] = { ...entry }
        added++
      }
    }
  }
  return added
}

/** How long ago a moment was, in words: `5 min ago`. */
export function ago(unix: number, now = Date.now() / 1000): string {
  const seconds = Math.max(0, now - unix)
  if (seconds < 45) return 'just now'
  if (seconds < 90 * 60) return `${Math.round(seconds / 60)} min ago`
  if (seconds < 36 * 3600) return `${Math.round(seconds / 3600)} h ago`
  if (seconds < 45 * 86400) return `${Math.round(seconds / 86400)} d ago`
  return new Date(unix * 1000).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' })
}

export function dateTimeOf(unix: number): string {
  return new Date(unix * 1000).toLocaleString(undefined, {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  })
}
