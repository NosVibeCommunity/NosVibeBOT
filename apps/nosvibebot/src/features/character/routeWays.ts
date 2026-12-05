import { useEffect, useState } from 'react'
import { commands } from '../../bridge/commands.ts'
import type { Position } from '../../protocol.ts'

/** How long the points have to stay put before the ways between them are asked for (while one is dragged, they do not). */
const SETTLE_MS = 150

/** One leg of a route: from a point to the next. */
export interface Leg {
  from: Position
  to: Position
  /**
   * The cells where the way turns, `to` last, as the bot walks it around the walls of the map; `null` if the map has
   * no way there, `undefined` while that is not known (straight, then).
   */
  way: Position[] | null | undefined
}

const keyOf = (from: Position, to: Position) => `${from.x},${from.y}>${to.x},${to.y}`

/**
 * The legs of a route on a map, each with the way the bot walks it: from each point to the next, and from the last back
 * to the first if the route is `closed`.
 */
export function useRouteWays(clientId: string, mapId: number, points: Position[], closed: boolean): Leg[] {
  const legs = Array.from({ length: closed && points.length > 1 ? points.length : Math.max(0, points.length - 1) }, (_, i) => ({
    from: points[i] as Position,
    to: points[(i + 1) % points.length] as Position,
  }))
  /** The ways known, by the leg they are of; `null` once it is known the game files have no grid of the map. */
  const [ways, setWays] = useState<Map<string, Position[] | null> | null>(new Map())

  const asked = points.map((point) => `${point.x},${point.y}`).join(' ') + (closed ? ' closed' : '')
  useEffect(() => {
    if (points.length < 2) return
    let current = true
    const timer = setTimeout(() => {
      commands.routeWays(clientId, mapId, points, closed).then(
        (found) => {
          if (!current) return
          if (found === null) return setWays(null)
          setWays((known) => {
            const next = new Map(known)
            found.forEach((way, i) => next.set(keyOf(points[i] as Position, points[(i + 1) % points.length] as Position), way))
            return next
          })
        },
        // Without the game files, the legs stay straight.
        () => undefined,
      )
    }, SETTLE_MS)
    return () => {
      current = false
      clearTimeout(timer)
    }
    // `asked` says everything `points` and `closed` do.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [clientId, mapId, asked])

  // A map with another grid: what was known is not.
  useEffect(() => setWays(new Map()), [clientId, mapId])

  return legs.map((leg) => ({ ...leg, way: ways === null ? undefined : ways.get(keyOf(leg.from, leg.to)) }))
}
