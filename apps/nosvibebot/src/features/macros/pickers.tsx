// Picking an item, a skill or an NPC for a step or a check: what the character has first
// (its bags, its skill bar, the NPCs around it), and everything the game files know.

import { type CSSProperties, useEffect, useRef, useState } from 'react'
import { useCatalogSearch } from '../../shared/catalog.ts'
import { useEntities } from '../character/entities.ts'
import { useInventory, useSkills } from '../character/queries.ts'
import type { Character } from '../party/party.ts'
import type { CatalogKind, GameRef } from '../../protocol.ts'
import { GameIcon, MonsterIcon } from '../../shared/GameIcon.tsx'
import { Icon } from '@nosvibebot/ui'
import { useEnv } from './inputs.tsx'

export type RefKind = 'item' | 'skill' | 'npc'

/** One thing the list offers. */
interface Entry extends GameRef {
  /** A line under the name: how many the character carries, the skill's reach… */
  meta?: string
}

const NOUN: Record<RefKind, string> = { item: 'item', skill: 'skill', npc: 'NPC' }
const OWNED: Record<RefKind, string> = { item: 'In the bags', skill: 'On the skill bar', npc: 'On this map' }
const CATALOG: Record<RefKind, CatalogKind> = { item: 'item', skill: 'skill', npc: 'monster' }

/**
 * What the character has of a kind: asked for while something offers it, and for NPCs the
 * map is watched meanwhile.
 */
function useOwned(character: Character | undefined, kind: RefKind): Entry[] {
  const inventory = useInventory(kind === 'item' ? character : undefined)
  const skills = useSkills(kind === 'skill' ? character : undefined)
  const entities = useEntities(kind === 'npc' ? character : undefined)
  const byVnum = new Map<number, Entry>()
  if (kind === 'item') {
    const counts = new Map<number, number>()
    for (const bag of inventory ?? []) {
      for (const item of bag.items) {
        const count = (counts.get(item.vnum) ?? 0) + item.quantity
        counts.set(item.vnum, count)
        byVnum.set(item.vnum, { vnum: item.vnum, name: item.name, icon: item.icon, meta: `${count} in the ${bag.type} bag` })
      }
    }
  } else if (kind === 'skill') {
    for (const skill of skills?.skills ?? []) {
      if (!skill.castable) continue
      const reach = skill.range > 0 ? `reaches ${skill.range} cells` : 'on the character'
      byVnum.set(skill.vnum, { vnum: skill.vnum, name: skill.name, icon: skill.icon, meta: reach })
    }
  } else {
    for (const entity of entities ?? []) {
      if (entity.type !== 'npc' || entity.isPet || entity.isPartner) continue
      byVnum.set(entity.vnum, {
        vnum: entity.vnum,
        name: entity.name,
        icon: entity.icon,
        meta: `at ${entity.position.x}, ${entity.position.y}`,
      })
    }
  }
  return [...byVnum.values()].sort((a, b) => a.name.localeCompare(b.name))
}

function EntryIcon({ kind, entry }: { kind: RefKind; entry: GameRef }) {
  const { source } = useEnv()
  if (kind === 'npc') return <MonsterIcon source={source} vnum={entry.vnum} icon={entry.icon || undefined} name={entry.name || '?'} />
  return <GameIcon source={source} id={entry.icon ?? 0} />
}

/** An item, a skill or an NPC, shown with its icon; a click opens the list to pick another. */
export function RefPicker({ kind, value, onChange }: { kind: RefKind; value: GameRef; onChange: (ref: GameRef) => void }) {
  const { readOnly } = useEnv()
  const [place, setPlace] = useState<CSSProperties>()
  const open = place !== undefined
  const box = useRef<HTMLSpanElement>(null)

  // Floats over the page, so that no scrolling pane cuts it off: below the chip, or above
  // it near the bottom of the window.
  const toggle = () => {
    if (open || !box.current) return setPlace(undefined)
    const chip = box.current.getBoundingClientRect()
    const left = Math.max(8, Math.min(chip.left, window.innerWidth - 376))
    setPlace(chip.bottom + 400 > window.innerHeight ? { left, bottom: window.innerHeight - chip.top + 6 } : { left, top: chip.bottom + 6 })
  }

  // Closes when the pointer goes down anywhere else, or something scrolls under it.
  useEffect(() => {
    if (!open) return
    const away = (event: Event) => {
      if (!box.current?.contains(event.target as Node)) setPlace(undefined)
    }
    document.addEventListener('pointerdown', away)
    document.addEventListener('scroll', away, true)
    return () => {
      document.removeEventListener('pointerdown', away)
      document.removeEventListener('scroll', away, true)
    }
  }, [open])

  const chosen = value.vnum > 0
  return (
    <span className="ref-picker" ref={box}>
      <button
        type="button"
        className="ref-chip"
        data-missing={!chosen || undefined}
        disabled={readOnly}
        aria-expanded={open}
        onClick={toggle}
        title={chosen ? `vnum ${value.vnum}` : undefined}
      >
        {chosen && (
          <span className="ref-icon">
            <EntryIcon kind={kind} entry={value} />
          </span>
        )}
        <span className="ref-name">{chosen ? value.name || `#${value.vnum}` : `Choose the ${NOUN[kind]}`}</span>
        {!readOnly && <Icon name="chevron" />}
      </button>
      {place && (
        <PickerList
          kind={kind}
          value={value}
          place={place}
          onPick={(entry) => {
            onChange({ vnum: entry.vnum, name: entry.name, icon: entry.icon })
            setPlace(undefined)
          }}
          onClose={() => setPlace(undefined)}
        />
      )}
    </span>
  )
}

interface ListProps {
  kind: RefKind
  value: GameRef
  place: CSSProperties
  onPick: (entry: Entry) => void
  onClose: () => void
}

/** The list a picker opens: what the character has, or everything in the game files. */
function PickerList({ kind, value, place, onPick, onClose }: ListProps) {
  const { character, source } = useEnv()
  const owned = useOwned(character, kind)
  const [tab, setTab] = useState<'owned' | 'all'>(owned.length > 0 ? 'owned' : 'all')
  const [text, setText] = useState('')
  const [query, setQuery] = useState('')
  useEffect(() => {
    const timer = setTimeout(() => setQuery(text), 180)
    return () => clearTimeout(timer)
  }, [text])

  const found = useCatalogSearch(tab === 'all' ? source : undefined, CATALOG[kind], query)
  const words = text.trim().toLowerCase()
  const typedVnum = /^\d+$/.test(words) ? Number(words) : undefined
  const rows: Entry[] =
    tab === 'owned'
      ? owned.filter((entry) => !words || entry.name.toLowerCase().includes(words) || `${entry.vnum}` === words)
      : (found ?? []).map((entry) => ({
          vnum: entry.vnum,
          name: entry.name,
          icon: entry.icon,
          meta: `vnum ${entry.vnum}${entry.level ? ` · level ${entry.level}` : ''}`,
        }))
  // A vnum the game files do not know (a private server's, say) can be taken as it is.
  if (typedVnum !== undefined && !rows.some((row) => row.vnum === typedVnum)) rows.push({ vnum: typedVnum, name: '', meta: 'by its vnum' })

  const status =
    tab === 'all'
      ? !source
        ? 'Set the game files folder in Settings to search everything.'
        : !words
          ? `Type a name or a vnum to search every ${NOUN[kind]} of the game.`
          : found === undefined || query !== text
            ? 'Searching the game files…'
            : rows.length === 0
              ? `No ${NOUN[kind]} is called that.`
              : undefined
      : rows.length === 0
        ? words
          ? `Nothing ${OWNED[kind].toLowerCase()} is called that.`
          : `Nothing ${OWNED[kind].toLowerCase()}.`
        : undefined

  return (
    <div
      className="picker-pop"
      style={place}
      role="dialog"
      aria-label={`Choose the ${NOUN[kind]}`}
      onKeyDown={(e) => e.key === 'Escape' && onClose()}
    >
      <div className="picker-head">
        {owned.length > 0 && (
          <div className="picker-tabs" role="tablist">
            <button type="button" role="tab" aria-selected={tab === 'owned'} onClick={() => setTab('owned')}>
              {OWNED[kind]} <small>{owned.length}</small>
            </button>
            <button type="button" role="tab" aria-selected={tab === 'all'} onClick={() => setTab('all')}>
              All {NOUN[kind]}s
            </button>
          </div>
        )}
        <label className="api-search">
          <Icon name="search" />
          <input
            className="field"
            // The list is opened to type into it.
            autoFocus
            placeholder={tab === 'owned' ? 'Filter by name or vnum' : 'Search by name or vnum'}
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && rows[0]) onPick(rows[0])
            }}
          />
        </label>
      </div>
      <div className="picker-rows">
        {status && <p className="catalog-status">{status}</p>}
        {rows.map((row) => (
          <button
            type="button"
            key={row.vnum}
            className="picker-row"
            data-chosen={row.vnum === value.vnum || undefined}
            onClick={() => onPick(row)}
          >
            <span className="ref-icon">
              <EntryIcon kind={kind} entry={row} />
            </span>
            <span className="picker-text">
              <b>{row.name || `vnum ${row.vnum}`}</b>
              <small className="muted">{row.meta ?? `vnum ${row.vnum}`}</small>
            </span>
            {row.vnum === value.vnum && <Icon name="check" />}
          </button>
        ))}
      </div>
    </div>
  )
}
