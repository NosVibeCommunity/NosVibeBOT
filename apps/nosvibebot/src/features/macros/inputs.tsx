// The small inputs steps and checks are made of. They take what they can from the
// character the macro is edited next to (where it stands, what it carries, its skills,
// the NPCs around it) and fall back to plain numbers without one.

import { createContext, useContext, useState } from 'react'
import type { Source } from '../configs/ConfigContent.tsx'
import type { Character } from '../party/party.ts'
import type { Cmp, MonsterKind } from '../../protocol.ts'
import { CMPS, CMP_LABEL, monsterOf } from './model.ts'
import { CatalogSearch } from '../character/CatalogSearch.tsx'
import { MonsterIcon } from '../../shared/GameIcon.tsx'
import { Icon } from '@nosvibebot/ui'

/** What the inputs of a macro editor work with. */
export interface EditorEnv {
  /** Whose game files icons and the catalog come from. */
  source: Source
  /** The character the macro is edited next to, if any. */
  character?: Character
  readOnly: boolean
  /** The step a run of this macro is at, to be highlighted. */
  activeStep?: number
  /** The names of the characters of the macro, in order. */
  characters: string[]
  /** Which of them is being edited. */
  self: number
  /** The characters in the game now: whoever stands on a map tells what is on it. */
  live: Character[]
}

export const EditorEnvContext = createContext<EditorEnv>({ source: undefined, readOnly: true, characters: [], self: 0, live: [] })
export const useEnv = () => useContext(EditorEnvContext)

interface NumberProps {
  value: number
  onChange: (value: number) => void
  min?: number
  max?: number
  step?: number
  label: string
  /** Wider for numbers with many digits. */
  wide?: boolean
}

/** A number typed in place. */
export function NumberInput({ value, onChange, min = 0, max = 1_000_000_000, step = 1, label, wide }: NumberProps) {
  const { readOnly } = useEnv()
  return (
    <input
      className="field num"
      data-wide={wide || undefined}
      type="number"
      aria-label={label}
      title={label}
      min={min}
      max={max}
      step={step}
      value={value}
      disabled={readOnly}
      onChange={(e) => {
        const typed = Number(e.target.value)
        // Counted in whole steps: a fraction typed where whole numbers are meant is not one.
        const next = Number.isInteger(step) ? Math.round(typed) : typed
        if (Number.isFinite(next)) onChange(Math.max(min, Math.min(max, next)))
      }}
    />
  )
}

export function TextInput({
  value,
  onChange,
  label,
  placeholder,
  grow,
}: {
  value: string
  onChange: (value: string) => void
  label: string
  placeholder?: string
  grow?: boolean
}) {
  const { readOnly } = useEnv()
  return (
    <input
      className="field"
      data-grow={grow || undefined}
      aria-label={label}
      placeholder={placeholder ?? label}
      value={value}
      disabled={readOnly}
      onChange={(e) => onChange(e.target.value)}
    />
  )
}

export function Select<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T
  options: [T, string][]
  onChange: (value: T) => void
  label: string
}) {
  const { readOnly } = useEnv()
  return (
    <select className="field" aria-label={label} value={value} disabled={readOnly} onChange={(e) => onChange(e.target.value as T)}>
      {options.map(([key, text]) => (
        <option key={key} value={key}>
          {text}
        </option>
      ))}
    </select>
  )
}

export function CmpSelect({ value, onChange }: { value: Cmp; onChange: (cmp: Cmp) => void }) {
  return <Select label="Compared how" value={value} options={CMPS.map((cmp) => [cmp, CMP_LABEL[cmp]])} onChange={onChange} />
}

/** A cell of the map: x and y, or where the character stands. */
export function CellInput({ x, y, onChange }: { x: number; y: number; onChange: (cell: { x: number; y: number }) => void }) {
  const { character, readOnly } = useEnv()
  const here = character?.client.game?.player.position
  return (
    <span className="inline-fields">
      <span className="muted">x</span>
      <NumberInput label="x" value={x} max={1000} onChange={(value) => onChange({ x: value, y })} />
      <span className="muted">y</span>
      <NumberInput label="y" value={y} max={1000} onChange={(value) => onChange({ x, y: value })} />
      {here && !readOnly && (
        <button className="chip" title="Where the character stands now" onClick={() => onChange({ x: here.x, y: here.y })}>
          Here
        </button>
      )}
    </span>
  )
}

/** A map: its id, or the one the character is on. */
export function MapInput({
  mapId,
  mapName,
  onChange,
}: {
  mapId: number
  mapName?: string
  onChange: (map: { mapId: number; mapName?: string }) => void
}) {
  const { character, readOnly } = useEnv()
  const current = character?.client.game?.map
  return (
    <span className="inline-fields">
      <span className="muted">map</span>
      <NumberInput
        label="Map id"
        value={mapId}
        max={100_000}
        onChange={(id) => onChange({ mapId: id, mapName: id === current?.id ? current.name : undefined })}
      />
      {mapName && <span className="ref-name">{mapName}</span>}
      {current && !readOnly && current.id !== mapId && (
        <button
          className="chip"
          title={`The map the character is on: ${current.name}`}
          onClick={() => onChange({ mapId: current.id, mapName: current.name || undefined })}
        >
          This map
        </button>
      )}
    </span>
  )
}

/** Some kinds of monster; none means any monster. */
export function MonsterList({ monsters, onChange }: { monsters: MonsterKind[]; onChange: (monsters: MonsterKind[]) => void }) {
  const { source, readOnly } = useEnv()
  const [adding, setAdding] = useState(false)
  return (
    <span className="monster-list">
      {monsters.length === 0 && <span className="muted">any monster</span>}
      {monsters.map((monster) => (
        <span key={monster.vnum} className="tag monster-tag">
          <MonsterIcon source={source} vnum={monster.vnum} icon={monster.icon} name={monster.name} />
          {monster.name || `#${monster.vnum}`}
          {!readOnly && (
            <button
              className="icon-btn"
              aria-label={`Remove ${monster.name}`}
              onClick={() => onChange(monsters.filter((m) => m.vnum !== monster.vnum))}
            >
              <Icon name="x" />
            </button>
          )}
        </span>
      ))}
      {!readOnly && (
        <button className="chip" aria-pressed={adding} onClick={() => setAdding(!adding)}>
          <Icon name="plus" />
          {monsters.length === 0 ? 'Only some' : 'Monster'}
        </button>
      )}
      {adding && (
        <span className="ref-search">
          <CatalogSearch
            source={source}
            kind="monster"
            action="Add it"
            isUsed={(vnum) => monsters.some((monster) => monster.vnum === vnum)}
            usedLabel="listed"
            onPick={(entry) => onChange([...monsters, monsterOf(entry)])}
          />
        </span>
      )}
    </span>
  )
}

/** "is" or "is not", for checks that hold or not. */
export function NotSelect({ not, onChange, yes, no }: { not?: boolean; onChange: (not: boolean) => void; yes: string; no: string }) {
  return (
    <Select
      label="Whether"
      value={not ? 'no' : 'yes'}
      options={[
        ['yes', yes],
        ['no', no],
      ]}
      onChange={(value) => onChange(value === 'no')}
    />
  )
}
