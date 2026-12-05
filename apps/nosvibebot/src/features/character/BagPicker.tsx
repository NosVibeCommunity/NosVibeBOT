import { useState } from 'react'
import type { Bag, BagType, InventoryItem, ItemKind } from '../../protocol.ts'
import { GameIcon } from '../../shared/GameIcon.tsx'

const BAG_LABEL: Record<BagType, string> = {
  equipment: 'Equipment',
  main: 'Main',
  etc: 'Etc',
  specialists: 'Specialists',
  costumes: 'Costumes',
}

/** The bags the game uses an item from when asked to; what is elsewhere is worn, not used. */
const USABLE: ReadonlySet<BagType> = new Set(['main', 'etc'])

/** What the inventory can be narrowed down to. Food is eaten like a snack, so it goes with them. */
const FILTERS: { key: 'potions' | 'snacks'; label: string; kinds: ItemKind[] }[] = [
  { key: 'potions', label: 'Potions', kinds: ['potion'] },
  { key: 'snacks', label: 'Snacks', kinds: ['food', 'snack'] },
]

const KIND_LABEL: Record<ItemKind, string> = { potion: 'Potion', food: 'Food', snack: 'Snack' }

const formatNumber = (n: number) => n.toLocaleString('en-US')

/** The slots of a bag to draw: every slot the character may use, or just the filled ones. */
function slotsOf(bag: Bag): (InventoryItem | undefined)[] {
  if (bag.slots === undefined) return bag.items
  const last = bag.items.at(-1)?.slot ?? -1
  const bySlot = new Map(bag.items.map((item) => [item.slot, item]))
  return Array.from({ length: Math.max(bag.slots, last + 1) }, (_, slot) => bySlot.get(slot))
}

interface Props {
  source: { clientId: string }
  /** Absent until the inventory has been read. */
  bags: Bag[] | undefined
  /** Whether the bot already uses items of this vnum. */
  isUsed: (vnum: number) => boolean
  /** Called with an item of a usable bag that is not used yet. */
  onPick: (item: InventoryItem) => void
  /** Whether items of every bag can be picked, not only those the game uses items from. */
  anyBag?: boolean
  /** What the bot does with an item `isUsed` holds for, in a few words. */
  usedLabel?: string
}

/**
 * What the character carries, bag by bag as in the game's inventory window, to pick what
 * the bot uses from. The checkboxes narrow it down to potions, snacks or both.
 */
export function BagPicker({ source, bags, isUsed, onPick, anyBag, usedLabel = 'used by the bot' }: Props) {
  const [bagType, setBagType] = useState<BagType>('main')
  const [only, setOnly] = useState<ReadonlySet<string>>(new Set())
  const [pointed, setPointed] = useState<InventoryItem>()

  const kinds = FILTERS.filter(({ key }) => only.has(key)).flatMap(({ kinds }) => kinds)
  const filtered = kinds.length > 0
  const shows = (item: InventoryItem) => !filtered || (item.kind !== undefined && kinds.includes(item.kind))
  const toggle = (key: string) =>
    setOnly((current) => {
      const next = new Set(current)
      if (!next.delete(key)) next.add(key)
      return next
    })

  const bag = bags?.find((b) => b.type === bagType) ?? bags?.[0]
  const usable = bag !== undefined && (anyBag || USABLE.has(bag.type))
  // Narrowed down, only what matches is drawn; otherwise the bag as the game shows it, empty slots and all.
  const slots = !bag ? [] : filtered ? bag.items.filter(shows) : slotsOf(bag)

  return (
    <section className="pane">
      <h3>
        In the bags
        <span className="end ticks" role="group" aria-label="Show only">
          {FILTERS.map(({ key, label }) => (
            <label key={key}>
              <input type="checkbox" checked={only.has(key)} onChange={() => toggle(key)} />
              {label}
            </label>
          ))}
        </span>
      </h3>
      {bags && bag && (
        <div className="chips" role="group" aria-label="Bag">
          {bags.map((b) => (
            <button
              key={b.type}
              className="chip"
              aria-pressed={b.type === bag.type}
              onClick={() => {
                setBagType(b.type)
                setPointed(undefined)
              }}
            >
              {BAG_LABEL[b.type]}
              <span>{b.items.filter(shows).length}</span>
            </button>
          ))}
        </div>
      )}
      <div className="pane-scroll">
        {!bags ? (
          <p className="pane-empty">Reading the inventory…</p>
        ) : !bag ? (
          <p className="pane-empty">The game shows no inventory for this character.</p>
        ) : slots.length === 0 ? (
          <p className="pane-empty">
            <b>{filtered ? 'None in this bag' : 'Empty'}</b>
            {filtered ? 'Look in another bag, or untick the boxes to see everything.' : 'Nothing is in this bag.'}
          </p>
        ) : (
          <div className="bag">
            {slots.map((item, index) => {
              if (!item) return <span key={`empty-${index}`} className="slot" />
              const used = isUsed(item.vnum)
              return (
                <button
                  key={item.slot}
                  className="slot"
                  data-used={used || undefined}
                  disabled={!usable || used}
                  aria-label={`${item.name || `Item ${item.vnum}`}${used ? `, ${usedLabel}` : ''}`}
                  onMouseEnter={() => setPointed(item)}
                  onMouseLeave={() => setPointed(undefined)}
                  onFocus={() => setPointed(item)}
                  onBlur={() => setPointed(undefined)}
                  onClick={() => onPick(item)}
                >
                  <GameIcon source={source} id={item.icon} />
                  {item.quantity > 1 && <span className="qty">{item.quantity}</span>}
                </button>
              )
            })}
          </div>
        )}
      </div>
      <p className="bag-detail">
        {pointed ? (
          <>
            <b>{pointed.name || `Item ${pointed.vnum}`}</b>
            <span>× {formatNumber(pointed.quantity)}</span>
            <span className="muted">
              {pointed.kind && `${KIND_LABEL[pointed.kind]}, `}
              {isUsed(pointed.vnum) ? 'used by the bot' : `vnum ${pointed.vnum}`}
            </span>
          </>
        ) : (
          <span className="muted">
            {usable ? 'Click an item to have the bot use it.' : 'The bot uses items from the Main and Etc bags only.'}
          </span>
        )}
      </p>
    </section>
  )
}
