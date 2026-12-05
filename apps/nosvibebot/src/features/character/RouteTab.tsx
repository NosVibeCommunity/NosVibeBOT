import { type MouseEvent, type PointerEvent, useEffect, useRef, useState } from 'react'
import { useGameImage } from '../../shared/gameImage.ts'
import { useLibrary } from '../configs/library.ts'
import { type Character, sourceOf } from '../party/party.ts'
import type { GameMap, PointKind, Route, RoutePoint } from '../../protocol.ts'
import { Icon, Notice } from '@nosvibebot/ui'
import { cellStyle, viewStyle } from './MiniMap.tsx'
import { SortableList } from '../../shared/SortableList.tsx'
import { NumberSetting, Toggle } from './fields.tsx'
import { useEntities } from './entities.ts'
import { useRouteWays } from './routeWays.ts'

const KIND_LABEL: Record<PointKind, string> = { kill: 'Kill', walk: 'Walk', portal: 'Portal', macro: 'Macro' }

/** What a click on the kind of a point that is not a portal makes of it. */
const NEXT_KIND: Record<Exclude<PointKind, 'portal'>, PointKind> = { kill: 'walk', walk: 'macro', macro: 'kill' }

/** The middle button, in a mouse event. */
const MIDDLE = 1

interface Cell {
  x: number
  y: number
}

/**
 * Tells which cells of a map can be walked on, from its layout image (one pixel per cell,
 * walkable cells opaque). `undefined` until the image has been read.
 */
export function useWalkable(layout: string | undefined): ((cell: Cell) => boolean) | undefined {
  const [grid, setGrid] = useState<{ width: number; pixels: Uint8ClampedArray }>()
  useEffect(() => {
    setGrid(undefined)
    if (!layout) return
    const image = new Image()
    // The app serves it from another origin: asked for like this, its pixels may be read.
    image.crossOrigin = 'anonymous'
    image.onload = () => {
      const canvas = document.createElement('canvas')
      canvas.width = image.naturalWidth
      canvas.height = image.naturalHeight
      const context = canvas.getContext('2d')
      if (!context) return
      context.drawImage(image, 0, 0)
      setGrid({ width: canvas.width, pixels: context.getImageData(0, 0, canvas.width, canvas.height).data })
    }
    image.src = layout
    return () => {
      image.onload = null
    }
  }, [layout])
  // The alpha of a pixel is the last of its four bytes.
  return grid && (({ x, y }) => (grid.pixels[(y * grid.width + x) * 4 + 3] ?? 0) > 0)
}

/** Index of the point nearest to a cell. */
function nearestTo(points: RoutePoint[], cell: Cell): number | undefined {
  let nearest: number | undefined
  let least = Infinity
  points.forEach((point, index) => {
    const distance = Math.hypot(point.x - cell.x, point.y - cell.y)
    if (distance < least) [nearest, least] = [index, distance]
  })
  return nearest
}

interface Props {
  character: Character
  map: GameMap
  /** The route of `map`, and how it is changed. */
  route: Route
  change: (apply: (route: Route) => Route) => void
}

/**
 * The way the bot goes on the character's map: points placed on the map, walked in order.
 * On the map the left button is for kill points, the right one for walk points and the
 * middle one removes; a click on a portal adds going through it.
 */
export function RouteTab({ character, map, route, change }: Props) {
  const library = useLibrary()
  const macros = (library.configs ?? []).filter((config) => config.kind === 'macro').sort((a, b) => a.name.localeCompare(b.name))
  const entities = useEntities(character)
  const layout = useGameImage(sourceOf(character), { kind: 'map', id: map.id })
  const walkable = useWalkable(layout)
  const view = useRef<HTMLDivElement>(null)

  /** Index of the point under the pointer, on the map or in the list. */
  const [pointed, setPointed] = useState<number>()
  /** The point being dragged on the map, and whether it has left its cell yet. */
  const drag = useRef<{ index: number; moved: boolean }>(undefined)

  const setRoute = (patch: Partial<Route>) => change((current) => ({ ...current, ...patch }))

  // Routes made before they kept the name of their map learn it here.
  const knowsMap = Boolean(route.mapName) || !map.name
  useEffect(() => {
    if (!knowsMap) change((current) => ({ ...current, mapName: map.name }))
  }, [knowsMap, map.name, change])
  const setPoints = (points: RoutePoint[]) => setRoute({ points })

  /** The cell under the pointer. */
  const cellAt = (event: { clientX: number; clientY: number }): Cell | undefined => {
    const box = view.current?.getBoundingClientRect()
    if (!box || box.width === 0) return undefined
    const along = (offset: number, size: number, cells: number) => Math.max(0, Math.min(cells - 1, Math.floor((offset / size) * cells)))
    return {
      x: along(event.clientX - box.left, box.width, map.width),
      y: along(event.clientY - box.top, box.height, map.height),
    }
  }
  const canStandOn = (cell: Cell) => walkable?.(cell) ?? true

  const addPoint = (cell: Cell | undefined, kind: PointKind) => {
    if (cell && canStandOn(cell)) setPoints([...route.points, { ...cell, kind }])
  }
  const removePoint = (index: number | undefined) => {
    if (index === undefined) return
    setPoints(route.points.filter((_, i) => i !== index))
    setPointed(undefined)
  }
  const patchPoint = (index: number, change: Partial<RoutePoint>) =>
    setPoints(route.points.map((point, i) => (i === index ? { ...point, ...change } : point)))

  const onPointMove = (event: PointerEvent, index: number) => {
    if (drag.current?.index !== index) return
    const cell = cellAt(event)
    const point = route.points[index]
    // A portal point stays on its portal.
    if (cell && point && point.kind !== 'portal' && (cell.x !== point.x || cell.y !== point.y) && canStandOn(cell)) {
      drag.current.moved = true
      patchPoint(index, cell)
    }
  }

  // The character as the watched map has it, which follows it as closely as the monsters; the
  // client's own report of it comes only once a second.
  const selfId = character.client.game?.player.id
  const self = entities?.find((entity) => entity.type === 'player' && entity.id === selfId) ?? character.client.game?.player
  const monsters = (entities ?? []).filter(
    (entity) => entity.type === 'monster' && entity.position.x < map.width && entity.position.y < map.height,
  )
  // As the bot walks it: around the walls, and from the last point back to the first if the route repeats (an Amulet
  // of Return takes it back instead).
  const legs = useRouteWays(character.client.id, map.id, route.points, route.repeat && !route.returnAmulet)
  const middle = (cell: Cell) => `${cell.x + 0.5},${cell.y + 0.5}`
  const stuck = legs.flatMap((leg, index) => (leg.way === null ? [index] : []))
  const seconds = (ms: number) => ms / 1000

  return (
    <div className="split route">
      <section className="route-map" aria-label={`Route on ${map.name || `map ${map.id}`}`}>
        <div className="map-stage">
          <div
            className="minimap-view route-view"
            ref={view}
            style={viewStyle(map)}
            onClick={(e) => addPoint(cellAt(e), 'kill')}
            onContextMenu={(e) => {
              e.preventDefault() // the right button places a point; no menu
              addPoint(cellAt(e), 'walk')
            }}
            // Pressing the middle button would start the browser's scrolling.
            onMouseDown={(e) => e.button === MIDDLE && e.preventDefault()}
            onAuxClick={(e) => {
              const cell = e.button === MIDDLE ? cellAt(e) : undefined
              if (cell) removePoint(nearestTo(route.points, cell))
            }}
          >
            {layout && <div className="minimap-ground" style={{ maskImage: `url(${layout})` }} />}
            {monsters.map((monster) => (
              <i key={monster.id} className="dot" data-kind="monster" style={cellStyle(map, monster.position)} />
            ))}
            {self && <i className="dot" data-kind="self" style={cellStyle(map, self.position)} />}
            {map.portals.map((portal) => {
              const goes = (e: MouseEvent) => {
                e.preventDefault()
                e.stopPropagation() // not a click on the ground
                setPoints([...route.points, { ...portal.position, kind: 'portal' }])
              }
              const behind = portal.targetMap === undefined ? 'another map' : `map #${portal.targetMap}`
              return (
                <button
                  key={`${portal.position.x},${portal.position.y}`}
                  className="portal"
                  style={cellStyle(map, portal.position)}
                  title={`Portal to ${behind}: click to go through it`}
                  aria-label={`Add going through the portal to ${behind}`}
                  onClick={goes}
                  onContextMenu={goes}
                />
              )
            })}
            <svg className="route-lines" viewBox={`0 0 ${map.width} ${map.height}`} preserveAspectRatio="none">
              {legs.map((leg, index) => (
                <polyline
                  key={index}
                  data-stuck={leg.way === null || undefined}
                  points={[leg.from, ...(leg.way ?? [leg.to])].map(middle).join(' ')}
                />
              ))}
            </svg>
            {route.points.map((point, index) => (
              <button
                // A point has no identity but its place in the route.
                key={index}
                className="route-point"
                data-kind={point.kind}
                data-pointed={index === pointed || undefined}
                aria-label={`Point ${index + 1}: ${point.kind} at ${point.x}, ${point.y}`}
                style={cellStyle(map, point)}
                onMouseEnter={() => setPointed(index)}
                onMouseLeave={() => setPointed(undefined)}
                // On a point the buttons choose its kind rather than place another one on top.
                onClick={(e) => {
                  e.stopPropagation()
                  if (!drag.current?.moved && point.kind === 'walk') patchPoint(index, { kind: 'kill' })
                  drag.current = undefined
                }}
                onContextMenu={(e) => {
                  e.preventDefault()
                  e.stopPropagation()
                  if (point.kind === 'kill') patchPoint(index, { kind: 'walk' })
                }}
                onPointerDown={(e) => {
                  if (e.button !== 0) return
                  e.currentTarget.setPointerCapture(e.pointerId)
                  drag.current = { index, moved: false }
                }}
                onPointerMove={(e) => onPointMove(e, index)}
                onPointerCancel={() => (drag.current = undefined)}
              >
                {index + 1}
              </button>
            ))}
          </div>
        </div>
        {stuck.length > 0 && (
          <Notice tone="bad">
            The bot finds no way{' '}
            {stuck.map((index) => `from point ${index + 1} to point ${((index + 1) % route.points.length) + 1}`).join(', ')}: a wall is in
            between. Move a point to where it can be walked to.
          </Notice>
        )}
        <ul className="keys" aria-label="How to place points">
          <li>
            <kbd>Left click</kbd>
            <i className="route-swatch" data-kind="kill" />
            kill point
          </li>
          <li>
            <kbd>Right click</kbd>
            <i className="route-swatch" data-kind="walk" />
            walk point
          </li>
          <li>
            <kbd>Middle click</kbd>
            remove the nearest
          </li>
          <li>
            <kbd>Drag</kbd>
            move a point
          </li>
          {map.portals.length > 0 && (
            <li>
              <i className="portal" />
              click a portal to go through it
            </li>
          )}
        </ul>
      </section>

      <div className="side">
        <section className="pane grow">
          <h3>
            Points
            {route.points.length > 0 && <span className="count">{route.points.length}</span>}
            <span className="end">
              {self && (
                <button
                  className="chip"
                  title="Add a kill point where the character stands"
                  onClick={() => addPoint(self.position, 'kill')}
                >
                  <Icon name="plus" />
                  Here
                </button>
              )}
              <button className="chip" disabled={route.points.length === 0} onClick={() => setPoints([])}>
                Clear
              </button>
            </span>
          </h3>
          <div className="pane-scroll">
            {route.points.length === 0 ? (
              <p className="pane-empty">
                <b>No points on this map</b>
                Click the map to place them. Without points the bot stays where it is and fights what comes near.
              </p>
            ) : (
              <SortableList
                items={route.points.map((point, index) => ({ point, index }))}
                keyOf={({ index }) => index}
                onReorder={(items) => setPoints(items.map(({ point }) => point))}
                aria-label="Points of the route, in the order they are walked"
              >
                {({ point }, index) => (
                  <div
                    className="point-row"
                    data-pointed={index === pointed || undefined}
                    onMouseEnter={() => setPointed(index)}
                    onMouseLeave={() => setPointed(undefined)}
                  >
                    <i className="route-badge" data-kind={point.kind}>
                      {index + 1}
                    </i>
                    <b>
                      {point.x}, {point.y}
                    </b>
                    <button
                      className="kind"
                      data-kind={point.kind}
                      disabled={point.kind === 'portal'}
                      title={point.kind === 'portal' ? 'Goes through the portal to the next map' : 'Switch between kill, walk and macro'}
                      onClick={() => point.kind !== 'portal' && patchPoint(index, { kind: NEXT_KIND[point.kind], macro: undefined })}
                    >
                      {KIND_LABEL[point.kind]}
                    </button>
                    {point.kind === 'macro' && (
                      <select
                        className="field point-macro"
                        aria-label={`The macro point ${index + 1} runs`}
                        data-missing={!point.macro || undefined}
                        value={point.macro ?? ''}
                        onChange={(e) => {
                          patchPoint(index, { macro: e.target.value || undefined })
                        }}
                      >
                        <option value="">{macros.length === 0 ? 'No macros yet' : 'Which macro?'}</option>
                        {macros.map((config) => (
                          <option key={config.id} value={config.id}>
                            {config.name}
                          </option>
                        ))}
                      </select>
                    )}
                    <button className="icon-btn" aria-label={`Remove point ${index + 1}`} onClick={() => removePoint(index)}>
                      <Icon name="x" />
                    </button>
                  </div>
                )}
              </SortableList>
            )}
          </div>
        </section>

        <section className="pane">
          <h3>Walking</h3>
          <Toggle
            label="Loop"
            hint="Start over after the last point. Otherwise the bot stops there."
            checked={route.repeat}
            onChange={(repeat) => setRoute({ repeat })}
          />
          <Toggle
            label="Walk with pets and partner"
            hint="They are sent to every point along with the character."
            checked={route.walkWithCompanions}
            onChange={(walkWithCompanions) => setRoute({ walkWithCompanions })}
          />
          <Toggle
            label="Wait for monsters to respawn"
            hint="Each round starts once a monster is near the first point."
            checked={route.waitForMonsters}
            onChange={(waitForMonsters) => setRoute({ waitForMonsters })}
          />
          <Toggle
            label="Amulet of Return after the last point"
            hint="Instead of walking back to the first point, the character goes to where it saved its place. If a monster breaks the dance off, the bot kills it and dances again. Without Loop, the bot stops once it is back. Needs an Amulet of Return (2071 or 10011) in the etc bag."
            checked={route.returnAmulet}
            onChange={(returnAmulet) => setRoute({ returnAmulet })}
          />
          <div className="numbers">
            <NumberSetting
              label="Random offset"
              unit="cells"
              value={route.randomize}
              max={10}
              onChange={(cells) => setRoute({ randomize: Math.round(cells) })}
            />
            <NumberSetting
              label="Wait at each point"
              unit="s"
              value={seconds(route.waitAtPointMs)}
              max={3600}
              step={0.5}
              onChange={(s) => setRoute({ waitAtPointMs: Math.round(s * 1000) })}
            />
            <NumberSetting
              label="Wait after the last"
              unit="s"
              value={seconds(route.waitAtEndMs)}
              max={3600}
              step={0.5}
              onChange={(s) => setRoute({ waitAtEndMs: Math.round(s * 1000) })}
            />
          </div>
        </section>
      </div>
    </div>
  )
}
