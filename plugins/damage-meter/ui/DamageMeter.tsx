import { type ClientInfo, type Plugin, type Player, usePlugin, usePluginEvents } from '@nosvibebot/plugin-sdk'
import { Button, Empty, Notice, Select, Toolbar } from '@nosvibebot/ui'
import { type CSSProperties, useEffect, useState } from 'react'
import styles from './meter.module.css'
import {
  BY_DAMAGE,
  type Column,
  type Row,
  type Snapshot,
  type Sort,
  amount,
  criticalRate,
  duration,
  perSecond,
  percent,
  shortAmount,
  sortBy,
  sorted,
  total,
} from './table.ts'

const COLUMNS: { column: Column; label: string; title?: string }[] = [
  { column: 'name', label: 'Character' },
  { column: 'damage', label: 'Damage', title: 'Everything it dealt, its pets and partner included' },
  { column: 'dps', label: 'DPS', title: 'Damage per second, over the time the meter counted' },
  { column: 'hits', label: 'Hits', title: 'Its own hits that landed' },
  { column: 'criticals', label: 'Crit', title: 'How many of its own hits were critical' },
  { column: 'maxHit', label: 'Max hit' },
  { column: 'kills', label: 'Kills', title: 'Monsters it dealt the last hit to' },
  { column: 'deaths', label: 'Deaths' },
]

/** The colour of each class, as the rest of the window has it. */
const CLASS_COLOR: Record<Player['class'], string> = {
  adventurer: 'var(--adventurer)',
  swordsman: 'var(--swordsman)',
  archer: 'var(--archer)',
  magician: 'var(--magician)',
  martial_artist: 'var(--martial)',
  unknown: 'var(--muted)',
}

/** The pictures of the portraits asked for so far, by icon: the same for every client and every row. */
const portraits = new Map<number, Promise<string | null>>()

/** The picture of a portrait icon, as a `data:` URL; `undefined` until it came, or if the game files have none. */
function usePortrait(plugin: Plugin, client: ClientInfo, icon: number | undefined): string | undefined {
  const [url, setUrl] = useState<string>()
  useEffect(() => {
    setUrl(undefined)
    if (icon === undefined) return
    let current = true
    let asked = portraits.get(icon)
    if (!asked) {
      asked = plugin.call<string | null>('portrait', { icon }, client).catch(() => {
        // Asked again next time: the game files may be found by then.
        portraits.delete(icon)
        return null
      })
      portraits.set(icon, asked)
    }
    asked.then((found) => current && setUrl(found ?? undefined))
    return () => {
      current = false
    }
    // An icon is the same picture whichever client asked for it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [plugin, icon])
  return url
}

/** The time now, once a second while `ticking`. */
function useNow(ticking: boolean): number {
  const [now, setNow] = useState(Date.now)
  useEffect(() => {
    if (!ticking) return
    const timer = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(timer)
  }, [ticking])
  return now
}

/** The damage of every character on the map, as one game client sees it. */
export function DamageMeter() {
  const plugin = usePlugin()
  const [clients, setClients] = useState<ClientInfo[]>()
  const [chosen, setChosen] = useState<string>()
  const client = clients?.find((c) => c.id === chosen) ?? clients?.[0]
  const [meter, setMeter] = useState<{ snapshot: Snapshot; at: number }>()
  const [sort, setSort] = useState<Sort>(BY_DAMAGE)
  const [error, setError] = useState<string>()
  const fail = (e: Error) => setError(e.message)
  const show = (snapshot: Snapshot) => {
    setMeter({ snapshot, at: Date.now() })
    setError(undefined)
  }

  // The clients with a character in the game: now, then as the plugin tells.
  useEffect(() => {
    plugin.call<ClientInfo[]>('clients').then(setClients, fail)
  }, [plugin])
  usePluginEvents<ClientInfo[]>({}, setClients)

  // The meter of the client looked through: now, then as it counts.
  const watched = client?.game ? `${client.id} ${client.game.player.id}` : undefined
  useEffect(() => {
    setMeter(undefined)
    let current = true
    // The answer about a client looked through before does not replace this one's.
    if (client) plugin.call<Snapshot>('meter', undefined, client).then((snapshot) => current && show(snapshot), fail)
    return () => {
      current = false
    }
    // `watched` says everything about `client` that matters here.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [plugin, watched])
  usePluginEvents<Snapshot>(client ? { clientId: client.id } : undefined, show)

  const on = meter?.snapshot.on ?? false
  const now = useNow(on)
  const elapsedMs = meter ? meter.snapshot.elapsedMs + (on ? Math.max(0, now - meter.at) : 0) : 0
  const rows = meter ? sorted(meter.snapshot.rows, sort, elapsedMs) : []
  const all = rows.reduce((sum, row) => sum + total(row), 0)
  const most = rows.reduce((top, row) => Math.max(top, total(row)), 0)

  const act = (method: 'switch' | 'reset', params?: unknown) => {
    if (client) plugin.call<Snapshot>(method, params, client).then(show, fail)
  }

  if (clients === undefined) return null
  if (!client) return <Empty title="Nobody is in the game">Start a game client and log in: its meter is here then.</Empty>

  return (
    <div className={styles.page}>
      <Toolbar
        end={
          <>
            <Button tone={on ? 'stop' : 'go'} onClick={() => act('switch', { on: !on })}>
              {on ? 'Stop' : 'Start'}
            </Button>
            <Button tone="line" disabled={!meter || (rows.length === 0 && elapsedMs === 0)} onClick={() => act('reset')}>
              Reset
            </Button>
          </>
        }
      >
        <label className={styles.client}>
          <span>Seen by</span>
          <Select value={client.id} onChange={(e) => setChosen(e.target.value)} aria-label="The game client the meter counts through">
            {clients.map((c) => (
              <option key={c.id} value={c.id}>
                {c.game?.player.name} · {c.game?.map.name}
              </option>
            ))}
          </Select>
        </label>
        <span className={styles.state} data-on={on || undefined}>
          {on ? 'Counting' : 'Off'}
        </span>
      </Toolbar>

      <dl className={styles.summary}>
        <div>
          <dt>Time</dt>
          <dd>{duration(elapsedMs)}</dd>
        </div>
        <div>
          <dt>Damage</dt>
          <dd title={amount(all)}>{shortAmount(all)}</dd>
        </div>
        <div>
          <dt>DPS</dt>
          <dd>{amount(elapsedMs >= 1000 ? all / (elapsedMs / 1000) : 0)}</dd>
        </div>
        <div>
          <dt>Characters</dt>
          <dd>{rows.length}</dd>
        </div>
      </dl>

      {error && <Notice tone="bad">{error}</Notice>}

      {rows.length === 0 ? (
        <Empty title={on ? 'Nothing has been hit yet' : 'The meter is off'}>
          {on
            ? 'Every hit on the map is counted from here on: the character’s, its pets’ and partner’s, and everyone else’s.'
            : 'Start it to count every hit on the map: the character’s, its pets’ and partner’s, and everyone else’s.'}
        </Empty>
      ) : (
        <div className={styles.frame}>
          <table className={styles.table}>
            <thead>
              <tr>
                <th className={styles.rank} scope="col">
                  #
                </th>
                {COLUMNS.map(({ column, label, title }) => {
                  const active = sort.by === column
                  return (
                    <th
                      key={column}
                      scope="col"
                      data-text={column === 'name' || undefined}
                      aria-sort={active ? (sort.descending ? 'descending' : 'ascending') : undefined}
                    >
                      <button type="button" title={title} onClick={() => setSort(sortBy(sort, column))}>
                        {label}
                        <span
                          className={styles.arrow}
                          data-active={active || undefined}
                          data-down={(active && sort.descending) || undefined}
                        />
                      </button>
                    </th>
                  )
                })}
              </tr>
            </thead>
            <tbody>
              {rows.map((row, index) => (
                <Line key={row.id} row={row} client={client} place={index + 1} all={all} most={most} elapsedMs={elapsedMs} />
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  )
}

interface LineProps {
  row: Row
  client: ClientInfo
  place: number
  all: number
  most: number
  elapsedMs: number
}

function Line({ row, client, place, all, most, elapsedMs }: LineProps) {
  const portrait = usePortrait(usePlugin(), client, row.portrait)
  const dealt = total(row)
  const tint = { '--tint': CLASS_COLOR[row.class ?? 'unknown'], '--fill': most > 0 ? dealt / most : 0 } as CSSProperties
  return (
    <tr data-self={row.isSelf || undefined} style={tint}>
      <td className={styles.rank}>{place}</td>
      <th scope="row" className={styles.name}>
        {portrait ? <img src={portrait} alt="" className={styles.portrait} /> : <i aria-hidden />}
        <span>{row.name}</span>
        {row.isSelf && <em>you</em>}
      </th>
      <td className={styles.damage}>
        <span className={styles.fill} aria-hidden />
        <b>{amount(dealt)}</b>
        <small>{percent(all > 0 ? dealt / all : 0)}</small>
        {row.companionDamage > 0 && <small title="Dealt by its pets and partner">pets {shortAmount(row.companionDamage)}</small>}
      </td>
      <td>{amount(perSecond(row, elapsedMs))}</td>
      <td title={`${amount(row.misses)} missed`}>{amount(row.hits)}</td>
      <td title={`${amount(row.criticals)} critical`}>{percent(criticalRate(row))}</td>
      <td>{amount(row.maxHit)}</td>
      <td>{amount(row.kills)}</td>
      <td data-bad={row.deaths > 0 || undefined}>{amount(row.deaths)}</td>
    </tr>
  )
}
