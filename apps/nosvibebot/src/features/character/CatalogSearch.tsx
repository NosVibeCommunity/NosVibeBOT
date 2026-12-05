import { useEffect, useId, useState } from 'react'
import { normalize, useCatalogSearch } from '../../shared/catalog.ts'
import type { CatalogEntry, CatalogKind } from '../../protocol.ts'
import { GameIcon, MonsterIcon } from '../../shared/GameIcon.tsx'

/** How long typing has to pause before the game files are searched. */
const DEBOUNCE_MS = 180

interface Props {
  /** The NosVibeBOT and client whose game files are searched; without one only a vnum can be added. */
  source: { clientId: string } | undefined
  kind: CatalogKind
  /** What adding does, on the button: "Attack it", "Ignore it", ... */
  action: string
  /** Whether the config already names this vnum. */
  isUsed: (vnum: number) => boolean
  /** What the config does with a vnum it names, for those rows. */
  usedLabel: string
  onPick: (entry: CatalogEntry) => void
}

const NOUN: Record<CatalogKind, string> = { monster: 'monster', item: 'item', skill: 'skill' }

/** A vnum typed in full, which can be added even if the game files do not have it. */
function typedVnum(text: string): number | undefined {
  const value = Number(text.trim())
  return text.trim() !== '' && Number.isInteger(value) && value >= 0 && value <= 0xffff ? value : undefined
}

/**
 * Adds a monster or item by its name or vnum, from every kind the game knows: the results
 * open above the box while there is text in it.
 */
export function CatalogSearch({ source, kind, action, isUsed, usedLabel, onPick }: Props) {
  const [text, setText] = useState('')
  const [query, setQuery] = useState('')
  const [active, setActive] = useState(0)
  const listId = useId()

  useEffect(() => {
    const timer = setTimeout(() => setQuery(text), DEBOUNCE_MS)
    return () => clearTimeout(timer)
  }, [text])

  const found = useCatalogSearch(source, kind, query)
  const settled = normalize(query) === normalize(text)
  const vnum = typedVnum(text)
  // A vnum the game files do not know (a monster of a private server, say) is offered as is.
  const unknownVnum = vnum !== undefined && found !== undefined && !found.some((entry) => entry.vnum === vnum)
  const rows: CatalogEntry[] = [...(found ?? []), ...(unknownVnum || (vnum !== undefined && !source) ? [{ vnum, name: '', icon: 0 }] : [])]
  const open = text.trim() !== ''
  const choosable = rows.filter((row) => !isUsed(row.vnum))
  const current = choosable[Math.min(active, choosable.length - 1)]

  const pick = (entry: CatalogEntry | undefined) => {
    if (!entry || isUsed(entry.vnum)) return
    onPick(entry)
    setText('')
    setQuery('')
    setActive(0)
  }

  const status = !source
    ? 'Start the game client to search by name; a vnum can be added as it is.'
    : !settled || found === undefined
      ? 'Searching the game files…'
      : rows.length === 0
        ? `No ${NOUN[kind]} is called that.`
        : undefined

  return (
    <form
      className="pane-foot catalog"
      onSubmit={(e) => {
        e.preventDefault()
        pick(current)
      }}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && open) {
          e.preventDefault()
          setText('')
        } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
          e.preventDefault()
          const step = e.key === 'ArrowDown' ? 1 : -1
          setActive((index) => Math.max(0, Math.min(choosable.length - 1, Math.min(index, choosable.length - 1) + step)))
        }
      }}
    >
      {open && (
        <div className="catalog-results" id={listId} role="listbox" aria-label={`${NOUN[kind]}s found`}>
          {status && <p className="catalog-status">{status}</p>}
          {rows.map((row) => {
            const used = isUsed(row.vnum)
            return (
              <button
                type="button"
                role="option"
                key={row.vnum}
                className="catalog-row"
                aria-selected={row === current}
                disabled={used}
                onMouseDown={(e) => e.preventDefault()} // keep the focus in the box
                onClick={() => pick(row)}
              >
                <span className="skill-icon">
                  {kind === 'monster' ? (
                    <MonsterIcon source={source} vnum={row.vnum} icon={row.icon || undefined} name={row.name} />
                  ) : (
                    <GameIcon source={source} id={row.icon} />
                  )}
                </span>
                <span className="skill-name">
                  <b>{row.name || `vnum ${row.vnum}`}</b>
                  <span className="muted">
                    {row.name ? `vnum ${row.vnum}` : 'not in the game files'}
                    {row.level ? ` · level ${row.level}` : ''}
                    {row.isBoss ? ' · boss' : ''}
                    {used ? ` · already ${usedLabel}` : ''}
                  </span>
                </span>
              </button>
            )
          })}
        </div>
      )}
      <input
        className="field grow"
        type="search"
        value={text}
        onChange={(e) => {
          setText(e.target.value)
          setActive(0)
        }}
        placeholder={`Find any ${NOUN[kind]} by name or vnum`}
        aria-label={`Find a ${NOUN[kind]}`}
        aria-controls={open ? listId : undefined}
        aria-expanded={open}
        role="combobox"
        autoComplete="off"
      />
      <button className="btn btn-line" disabled={!current}>
        {action}
      </button>
    </form>
  )
}
