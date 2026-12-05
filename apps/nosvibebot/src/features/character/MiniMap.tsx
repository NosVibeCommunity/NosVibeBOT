import { type CSSProperties, useMemo, useState } from 'react'
import { useGameImage } from '../../shared/gameImage.ts'
import { type Character, classLabel, sourceOf } from '../party/party.ts'
import type { Entity, EntityType, GameMap } from '../../protocol.ts'

/** Drawing order (later kinds on top) and how each kind is named in the legend. */
const KINDS: { type: EntityType; label: string }[] = [
  { type: 'item', label: 'Items' },
  { type: 'npc', label: 'NPCs' },
  { type: 'monster', label: 'Monsters' },
  { type: 'player', label: 'Players' },
]

const keyOf = (entity: Entity) => `${entity.type}:${entity.id}`

const levelOf = (entity: { level: number; heroLevel: number }) =>
  entity.heroLevel ? `Lv ${entity.level} (+${entity.heroLevel})` : `Lv ${entity.level}`

/** What the tooltip says about an entity: a title and a few lines. */
function describe(entity: Entity, ownerName: (id: number | undefined) => string | undefined) {
  const at = `${entity.position.x}, ${entity.position.y}`
  switch (entity.type) {
    case 'player':
      return {
        title: entity.name,
        tag: entity.isGm ? 'GM' : undefined,
        lines: [
          `${classLabel(entity.class)}, ${levelOf(entity)}`,
          `HP ${entity.hp.percent}%, MP ${entity.mp.percent}%`,
          entity.family && `Family: ${entity.family.name}`,
          entity.title && `Title: ${entity.title.name}`,
          `At ${at}, speed ${entity.speed}`,
        ],
      }
    case 'monster':
      return {
        title: entity.name || `Monster ${entity.vnum}`,
        lines: [
          `Monster, ${levelOf(entity)}`,
          `HP ${entity.hp.percent}%, MP ${entity.mp.percent}%`,
          `Vnum ${entity.vnum}, race ${entity.race}`,
          `At ${at}, speed ${entity.speed}`,
        ],
      }
    case 'npc': {
      const kind = entity.isPartner ? 'Partner' : entity.isPet ? 'Pet' : 'NPC'
      const owner = ownerName(entity.ownerId)
      return {
        title: entity.name || `NPC ${entity.vnum}`,
        lines: [
          `${kind}, ${levelOf(entity)}`,
          `HP ${entity.hp.percent}%, MP ${entity.mp.percent}%`,
          owner && `Belongs to ${owner}`,
          `Vnum ${entity.vnum}, race ${entity.race}`,
          `At ${at}, speed ${entity.speed}`,
        ],
      }
    }
    case 'item': {
      const owner = ownerName(entity.ownerId)
      return {
        title: entity.quantity > 1 ? `${entity.name || `Item ${entity.vnum}`} ×${entity.quantity}` : entity.name || `Item ${entity.vnum}`,
        tag: entity.isQuestItem ? 'Quest' : undefined,
        lines: ['Item on the ground', owner && `Dropped for ${owner}`, `Vnum ${entity.vnum}`, `At ${at}`],
      }
    }
  }
}

/** Places something on the map, in percent of its size, at the centre of a cell. */
export const cellStyle = (map: GameMap, { x, y }: { x: number; y: number }): CSSProperties => ({
  left: `${((x + 0.5) / map.width) * 100}%`,
  top: `${((y + 0.5) / map.height) * 100}%`,
})

/** Gives the view the map's proportions; inside a `.map-stage` it is then as large as fits. */
export const viewStyle = (map: GameMap) =>
  ({ aspectRatio: `${map.width} / ${map.height}`, '--ratio': map.width / map.height }) as CSSProperties

interface Props {
  character: Character
  map: GameMap
  /** Id of the character's own player, to tell it apart from the others. */
  selfId: number
  entities: Entity[] | undefined
  /** A short line beside the legend, such as where the character stands. */
  caption?: string
}

/** The character's map with a dot for everything that stands on it; hover a dot for details. */
export function MiniMap({ character, map, selfId, entities, caption }: Props) {
  const layout = useGameImage(sourceOf(character), { kind: 'map', id: map.id })
  const [hidden, setHidden] = useState<ReadonlySet<EntityType>>(new Set())
  const [hoveredKey, setHoveredKey] = useState<string>()

  const all = useMemo(() => entities ?? [], [entities])
  const playerNames = useMemo(() => new Map(all.filter((e) => e.type === 'player').map((e) => [e.id, e.name])), [all])
  const ownerName = (id: number | undefined) => (id === undefined ? undefined : (playerNames.get(id) ?? `player ${id}`))

  const toggle = (type: EntityType) =>
    setHidden((current) => {
      const next = new Set(current)
      if (!next.delete(type)) next.add(type)
      return next
    })

  // Only cells inside the map can be drawn; an entity elsewhere is one that is being removed.
  const inside = (e: Entity) => e.position.x < map.width && e.position.y < map.height
  const shown = KINDS.flatMap(({ type }) => (hidden.has(type) ? [] : all.filter((e) => e.type === type && inside(e))))
  const hovered = shown.find((e) => keyOf(e) === hoveredKey)
  const details = hovered && describe(hovered, ownerName)

  return (
    <section className="minimap" aria-label={`Map of ${map.name || `map ${map.id}`}`}>
      <div className="map-stage">
        <div className="minimap-view" style={viewStyle(map)}>
          {layout && <div className="minimap-ground" style={{ maskImage: `url(${layout})` }} />}
          {shown.map((entity) => (
            <i
              key={keyOf(entity)}
              className="dot"
              data-kind={entity.type === 'player' && entity.id === selfId ? 'self' : entity.type}
              style={cellStyle(map, entity.position)}
              onMouseEnter={() => setHoveredKey(keyOf(entity))}
              onMouseLeave={() => setHoveredKey((key) => (key === keyOf(entity) ? undefined : key))}
            />
          ))}
          {hovered && details && (
            <div
              className="minimap-tip"
              // Opens towards the middle of the map so that it never leaves it.
              data-side={`${hovered.position.y * 2 > map.height ? 'up' : 'down'} ${hovered.position.x * 2 > map.width ? 'left' : 'right'}`}
              style={cellStyle(map, hovered.position)}
            >
              <b>
                {details.title}
                {details.tag && <span className="tag">{details.tag}</span>}
              </b>
              {details.lines.filter(Boolean).map((line) => (
                <span key={line as string}>{line}</span>
              ))}
            </div>
          )}
          {!entities && (
            <p className="minimap-note">
              <span className="spinner" />
              Loading map entities…
            </p>
          )}
        </div>
      </div>
      <div className="minimap-legend" role="group" aria-label="Show on the map">
        {[...KINDS].reverse().map(({ type, label }) => (
          <button key={type} className="chip" aria-pressed={!hidden.has(type)} onClick={() => toggle(type)}>
            <i className="dot" data-kind={type} />
            {label}
            <span>{all.filter((e) => e.type === type).length}</span>
          </button>
        ))}
        {caption && <span className="minimap-caption">{caption}</span>}
      </div>
    </section>
  )
}
