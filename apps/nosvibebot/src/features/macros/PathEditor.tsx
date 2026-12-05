import { type MouseEvent, useEffect, useRef, useState } from 'react'
import { useGameImage } from '../../shared/gameImage.ts'
import { useEntities } from '../character/entities.ts'
import { nameOf } from '../party/party.ts'
import type { Entity, GameMap, PathPoint, Portal } from '../../protocol.ts'
import { useWalkable } from '../character/RouteTab.tsx'
import { Icon } from '@nosvibebot/ui'
import { cellStyle, viewStyle } from '../character/MiniMap.tsx'
import { useEnv } from './inputs.tsx'

interface Props {
  mapId?: number
  mapName?: string
  points: PathPoint[]
  onChange: (path: { mapId?: number; mapName?: string; points: PathPoint[] }) => void
}

/** The part of a route on one map: its points, by their place in the whole route. */
interface Leg {
  mapId?: number
  points: { point: PathPoint; index: number }[]
}

/** The route cut where it goes through portals: one leg per map. */
function legsOf(start: number | undefined, points: PathPoint[]): Leg[] {
  const legs: Leg[] = [{ mapId: start, points: [] }]
  points.forEach((point, index) => {
    legs[legs.length - 1]!.points.push({ point, index })
    if (point.portal) legs.push({ mapId: point.to, points: [] })
  })
  return legs
}

/**
 * A route walked without stopping: points picked on the map of the character, with what
 * stands there (monsters, NPCs, the character) and its portals. A click on the ground adds a
 * point, a click on a portal goes through it (the route goes on on the next map), a click on
 * a point takes it away.
 */
export function PathEditor({ mapId, mapName, points, onChange }: Props) {
  const { character, live, readOnly } = useEnv()
  const here = character?.client.game
  const start = mapId ?? here?.map.id
  const legs = legsOf(start, points)
  const [open, setOpen] = useState(points.length === 0 && !readOnly)
  const [shown, setShown] = useState(legs.length - 1)
  const leg = legs[Math.min(shown, legs.length - 1)]!
  const last = shown >= legs.length - 1

  const set = (next: PathPoint[]) =>
    onChange({ mapId: start, mapName: mapName ?? (start === here?.map.id ? here?.map.name || undefined : undefined), points: next })

  // A map the route goes onto is shown as soon as it is added.
  const count = legs.length
  const previous = useRef(count)
  useEffect(() => {
    if (count > previous.current) setShown(count - 1)
    previous.current = count
  }, [count])

  // Whoever stands on the map shown tells what is on it: the character of this column first.
  const onMap = [character, ...live].find((c) => c?.client.game && c.client.game.map.id === leg.mapId)
  const portalsHere = legs.flatMap((l) =>
    l.mapId === leg.mapId ? l.points.filter(({ point }) => point.portal).map(({ point }) => point) : [],
  )
  // The map is watched while it is drawn on.
  const entities = useEntities(open ? onMap : undefined)
  const mapName_ = onMap?.client.game?.map.name || (leg.mapId === start ? mapName : undefined)
  const summary =
    points.length === 0
      ? 'No points yet'
      : `${points.filter((p) => !p.portal).length} points${legs.length > 1 ? ` on ${legs.length} maps` : ''}`

  return (
    <div className="path-editor">
      <span className="inline-fields">
        <span className="path-summary">
          <Icon name="map" />
          {start === undefined ? 'The map the character is on' : mapName || `Map ${start}`}
          <small className="muted">· {summary}</small>
        </span>
        <button type="button" className="chip" aria-pressed={open} onClick={() => setOpen(!open)}>
          {open ? 'Hide the map' : readOnly ? 'Show on the map' : 'Edit on the map'}
        </button>
        {!readOnly && points.length > 0 && (
          <>
            <button type="button" className="chip" onClick={() => set(points.slice(0, -1))}>
              Undo
            </button>
            <button type="button" className="chip" onClick={() => window.confirm('Take away every point of this route?') && set([])}>
              Clear
            </button>
          </>
        )}
      </span>
      {open && (
        <div className="path-body">
          {legs.length > 1 && (
            <div className="path-legs" role="tablist" aria-label="Maps of the route">
              {legs.map((l, index) => (
                <button
                  key={index}
                  type="button"
                  role="tab"
                  aria-selected={index === Math.min(shown, legs.length - 1)}
                  onClick={() => setShown(index)}
                >
                  <b>{index + 1}</b>
                  {l.mapId === undefined ? 'Next map' : (l.mapId === leg.mapId && mapName_) || `Map ${l.mapId}`}
                  <small>{l.points.filter(({ point }) => !point.portal).length}</small>
                </button>
              ))}
            </div>
          )}
          {leg.mapId === undefined ? (
            <p className="muted small">
              {start === undefined
                ? 'Start the game with the character playing this column to draw on its map.'
                : 'The portal does not say where it leads: walk through it once, then draw here.'}
            </p>
          ) : (
            <LegMap
              mapId={leg.mapId}
              live={onMap?.client.game?.map}
              entities={entities}
              selfId={onMap?.client.game?.player.id}
              selfName={onMap ? nameOf(onMap) : undefined}
              portals={portalsHere}
              points={points}
              leg={leg}
              editable={!readOnly && last}
              readOnly={readOnly}
              onAdd={(point) => set([...points, point])}
              onRemove={(index) => set(points.filter((_, i) => i !== index))}
            />
          )}
          {!readOnly && !last && <p className="muted small">Points are added on the last map of the route.</p>}
        </div>
      )}
    </div>
  )
}

interface LegProps {
  mapId: number
  /** The map as a character on it sees it: its size and portals. */
  live?: GameMap
  entities?: Entity[]
  selfId?: number
  selfName?: string
  /** Portals the route goes through on this map, known even without a character there. */
  portals: PathPoint[]
  points: PathPoint[]
  leg: Leg
  editable: boolean
  readOnly: boolean
  onAdd: (point: PathPoint) => void
  onRemove: (index: number) => void
}

/** One map of a route, drawn with what stands on it. */
function LegMap({ mapId, live, entities, selfId, selfName, portals, leg, editable, readOnly, onAdd, onRemove }: LegProps) {
  const { source } = useEnv()
  const layout = useGameImage(source, { kind: 'map', id: mapId })
  const walkable = useWalkable(layout)
  const [size, setSize] = useState<{ width: number; height: number }>()
  const view = useRef<HTMLDivElement>(null)

  // The size of the map: from the game, or from its picture (a pixel per cell).
  useEffect(() => {
    if (live || !layout) return
    const image = new Image()
    // Asked for as the app asks for every image of the game (src-tauri/src/images.rs).
    image.crossOrigin = 'anonymous'
    image.onload = () => setSize({ width: image.naturalWidth, height: image.naturalHeight })
    image.src = layout
    return () => {
      image.onload = null
    }
  }, [live, layout])
  const map: GameMap | undefined = live ?? (size ? { id: mapId, name: '', width: size.width, height: size.height, portals: [] } : undefined)

  if (!layout)
    return <p className="muted small">The map comes from the game files: start a game client, or set the game folder in Settings.</p>
  if (!map) return <p className="muted small">Reading the map…</p>

  const cellAt = (event: MouseEvent): { x: number; y: number } | undefined => {
    const box = view.current?.getBoundingClientRect()
    if (!box || box.width === 0) return undefined
    const along = (offset: number, length: number, cells: number) => Math.max(0, Math.min(cells - 1, Math.floor((offset / length) * cells)))
    return { x: along(event.clientX - box.left, box.width, map.width), y: along(event.clientY - box.top, box.height, map.height) }
  }
  const allPortals: { position: { x: number; y: number }; targetMap?: number }[] = [
    ...map.portals.map((portal: Portal) => ({ position: portal.position, targetMap: portal.targetMap })),
    ...portals
      .filter((point) => !map.portals.some((p) => p.position.x === point.x && p.position.y === point.y))
      .map((point) => ({ position: { x: point.x, y: point.y }, targetMap: point.to })),
  ]
  const inside = (entity: Entity) => entity.position.x < map.width && entity.position.y < map.height
  const shown = (entities ?? []).filter(
    (entity) => inside(entity) && (entity.type === 'monster' || (entity.type === 'npc' && !entity.isPet && !entity.isPartner)),
  )
  const self = entities?.find((entity) => entity.type === 'player' && entity.id === selfId)
  const line = leg.points.map(({ point }) => `${point.x + 0.5},${point.y + 0.5}`).join(' ')
  const monsters = shown.filter((entity) => entity.type === 'monster').length

  return (
    <div className="path-map">
      <div className="map-stage path-stage">
        <div
          className="minimap-view route-view"
          ref={view}
          style={viewStyle(map)}
          data-readonly={!editable || undefined}
          onClick={(e) => {
            if (!editable) return
            const cell = cellAt(e)
            if (cell && (walkable?.(cell) ?? true)) onAdd({ x: cell.x, y: cell.y })
          }}
        >
          <div className="minimap-ground" style={{ maskImage: `url(${layout})` }} />
          {shown.map((entity) => (
            <i
              key={`${entity.type}:${entity.id}`}
              className="dot"
              data-kind={entity.type}
              style={cellStyle(map, entity.position)}
              title={entity.name}
            />
          ))}
          {self && <i className="dot" data-kind="self" style={cellStyle(map, self.position)} title={selfName} />}
          {allPortals.map((portal) => {
            const behind = portal.targetMap === undefined ? 'another map' : `map ${portal.targetMap}`
            return (
              <button
                key={`${portal.position.x},${portal.position.y}`}
                type="button"
                className="portal"
                style={cellStyle(map, portal.position)}
                title={editable ? `Portal to ${behind}: click to go through it` : `Portal to ${behind}`}
                aria-label={`Go through the portal to ${behind}`}
                disabled={!editable}
                onClick={(e) => {
                  e.stopPropagation() // not a click on the ground
                  onAdd({ ...portal.position, portal: true, ...(portal.targetMap !== undefined ? { to: portal.targetMap } : {}) })
                }}
              />
            )
          })}
          <svg className="route-lines" viewBox={`0 0 ${map.width} ${map.height}`} preserveAspectRatio="none" aria-hidden>
            <polyline points={line} />
          </svg>
          {leg.points.map(({ point, index }) => (
            <button
              key={index}
              type="button"
              className="route-point"
              data-kind={point.portal ? 'portal' : 'walk'}
              style={cellStyle(map, point)}
              title={readOnly ? `${index + 1}: ${point.x}, ${point.y}` : `${index + 1}: ${point.x}, ${point.y}, click to take it away`}
              disabled={readOnly}
              onClick={(e) => {
                e.stopPropagation()
                onRemove(index)
              }}
            >
              {index + 1}
            </button>
          ))}
        </div>
      </div>
      <ul className="keys" aria-label="On the map">
        {editable && <li>Click the ground to add a point</li>}
        {editable && allPortals.length > 0 && (
          <li>
            <i className="portal" />
            click a portal to go through it
          </li>
        )}
        {!readOnly && <li>click a point to take it away</li>}
        <li>
          <i className="dot" data-kind="monster" />
          {live ? `${monsters} monsters` : 'no character on this map: no monsters shown'}
        </li>
      </ul>
    </div>
  )
}
