import { type ClientInfo, definePlugin, usePlugin, usePluginEvents } from '@nosvibebot/plugin-sdk'
import { Button, Empty, Icon, Notice, Select, Switch, Toolbar } from '@nosvibebot/ui'
import { createContext, type ReactNode, useCallback, useContext, useEffect, useEffectEvent, useMemo, useRef, useState } from 'react'
import styles from './mobbing.module.css'
import { mobbingText, useMobbingLanguage } from './text.ts'

interface Progress {
  level: number
  xp: number
  max: number
}

interface Experience {
  start: Progress | null
  current: Progress | null
  gained: number
  levelProgress: number
  partial: boolean
}

interface ItemCount {
  vnum: number
  name: string | null
  dropped: number
  pickedUp: number
  used: number
}

interface MonsterName {
  id: number
  vnum: number | null
  name: string | null
  icon: number | null
}

interface Monster extends MonsterName {
  maxHp: number | null
  defeated: boolean
  rows: { id: number; name: string; damage: number }[]
}

interface KillCount extends MonsterName {
  own: number
  total: number
}

interface Snapshot {
  revision: number
  running: boolean
  elapsedMs: number
  started: boolean
  kills: number
  groupKills: number
  killedMonsters: KillCount[]
  partyKnown: boolean
  dropped: number
  error: string | null
  monsters: Monster[]
  stats: { xp: Experience[]; items: ItemCount[] }
}

const Text = createContext(mobbingText('auto', 'en'))

function duration(ms: number) {
  const seconds = Math.floor(ms / 1000)
  return [Math.floor(seconds / 3600), Math.floor((seconds % 3600) / 60), seconds % 60].map((n) => String(n).padStart(2, '0')).join(':')
}

const errorText = (error: unknown) => (error instanceof Error ? error.message : String(error))
const hear = () => {}

function MobbingPage() {
  return <Mobbing />
}

function MobbingWindow({ clientId, contribution }: { clientId?: string; contribution?: boolean }) {
  return <Mobbing initialClient={clientId} detached contribution={contribution} />
}

function Mobbing({
  initialClient = '',
  detached = false,
  contribution = false,
}: {
  initialClient?: string
  detached?: boolean
  contribution?: boolean
}) {
  const preference = useMobbingLanguage()
  const text = useMemo(() => mobbingText(preference), [preference])
  const { language, t } = text
  const plugin = usePlugin()
  const [clients, setClients] = useState<ClientInfo[]>()
  const [selection, setSelection] = useState(initialClient)
  const [error, setError] = useState('')
  const [pinned, setPinned] = useState(false)
  const client = clients?.find((entry) => entry.id === selection) ?? clients?.[0]
  const showClients = (found: ClientInfo[]) => {
    setClients(found)
    setError('')
  }

  usePluginEvents<ClientInfo[]>({}, showClients)
  useEffect(() => {
    let active = true
    plugin.call<ClientInfo[]>('clients').then(
      (found) => active && showClients(found),
      (reason: unknown) => active && setError(errorText(reason)),
    )
    return () => {
      active = false
    }
  }, [plugin])

  const open = (contribution: boolean) =>
    plugin
      .openWindow?.(client?.id ?? '', t(contribution ? 'contribution' : 'stats'), contribution)
      .catch((reason: unknown) => setError(errorText(reason)))
  const pin = () =>
    plugin.pinWindow?.(!pinned).then(
      () => setPinned(!pinned),
      (reason: unknown) => setError(errorText(reason)),
    )

  return (
    <div className={styles.page} data-detached={detached || undefined} lang={language}>
      <Toolbar
        end={
          detached ? (
            <Button tone="line" aria-pressed={pinned} onClick={() => void pin()}>
              {t('pin')}
            </Button>
          ) : undefined
        }
      >
        <label className={styles.field}>
          <span>{t('character')}</span>
          <Select value={client?.id ?? ''} disabled={!client} onChange={(event) => setSelection(event.target.value)}>
            {!client && <option value="">{t(clients ? 'missing' : 'loading')}</option>}
            {clients?.map((entry) => (
              <option key={entry.id} value={entry.id}>
                {entry.game?.player.name} · {entry.game?.map.name}
              </option>
            ))}
          </Select>
        </label>
        {!detached && (
          <>
            <Button tone="line" onClick={() => void open(true)}>
              {t('contribution')}
            </Button>
            <Button tone="line" onClick={() => void open(false)}>
              {t('stats')}
            </Button>
          </>
        )}
      </Toolbar>
      {error && <Notice tone="bad">{error}</Notice>}
      {detached &&
        (client?.game ? (
          <Text.Provider value={text}>
            <Session key={client.id + ':' + client.game.player.id} client={client} contribution={contribution} />
          </Text.Provider>
        ) : (
          clients && <Empty title={t('missing')} />
        ))}
    </div>
  )
}

function Session({ client, contribution }: { client: ClientInfo; contribution: boolean }) {
  const { t, number } = useContext(Text)
  const plugin = usePlugin()
  const [snapshot, setSnapshot] = useState<Snapshot>()
  const [loadError, setLoadError] = useState('')
  const [actionError, setActionError] = useState('')
  const [busy, setBusy] = useState(false)
  const [showConsumables, setShowConsumables] = useState(false)
  const show = useCallback((next: Snapshot) => {
    setSnapshot((previous) => (previous && previous.revision > next.revision ? previous : next))
  }, [])
  const loadSnapshot = useEffectEvent(() => plugin.call<Snapshot>('snapshot', contribution ? 'contribution' : 'stats', client))

  usePluginEvents({ clientId: client.id }, hear)
  useEffect(() => {
    let active = true
    let timer: ReturnType<typeof setTimeout>
    const poll = async () => {
      try {
        const found = await loadSnapshot()
        if (active) {
          show(found)
          setLoadError('')
        }
      } catch (reason) {
        if (active) setLoadError(errorText(reason))
      } finally {
        if (active) timer = setTimeout(poll, 750)
      }
    }
    void poll()
    return () => {
      active = false
      clearTimeout(timer)
    }
  }, [contribution, plugin, show])

  const act = async (method: 'start' | 'pause' | 'reset' | 'clear-contribution') => {
    setBusy(true)
    setActionError('')
    try {
      show(await plugin.call<Snapshot>(method, undefined, client))
    } catch (reason) {
      setActionError(errorText(reason))
    } finally {
      setBusy(false)
    }
  }

  const error = actionError || loadError || (!contribution && snapshot?.error)
  if (!snapshot) return error ? <Notice tone="bad">{error}</Notice> : <Empty title={t('loading')} />
  if (contribution)
    return (
      <>
        {error && <Notice tone="bad">{error}</Notice>}
        <Contribution snapshot={snapshot} client={client} />
        <section className={styles.footer}>
          <Button tone="line" disabled={busy || !snapshot.monsters.length} onClick={() => void act('clear-contribution')}>
            {t('clear')}
          </Button>
        </section>
      </>
    )

  return (
    <>
      {error && <Notice tone="bad">{error}</Notice>}
      <div className={styles.statsGrid} tabIndex={0} role="region" aria-label={t('stats')}>
        <StatsPanel title={t('kills')} valueLabel={t('ownGroup')} empty={!snapshot.killedMonsters.length}>
          {snapshot.killedMonsters.map((mob) => (
            <li key={(mob.vnum ? 'v' : 'i') + mob.id}>
              <GameLabel client={client} kind="monster" vnum={mob.vnum} name={mob.name} icon={mob.icon} fallback={mob.id} />
              <b>
                {number.format(mob.own)}/{number.format(mob.total)}
              </b>
            </li>
          ))}
          {snapshot.running && !snapshot.partyKnown && <li className={styles.note}>{t('groupPending')}</li>}
        </StatsPanel>
        <StatsPanel title={t('loot')} valueLabel={t('pickupDrop')} empty={!snapshot.stats.items.some((item) => item.dropped)}>
          {snapshot.stats.items
            .filter((item) => item.dropped > 0)
            .map((item) => (
              <li key={item.vnum}>
                <GameLabel kind="item" vnum={item.vnum} name={item.name} client={client} />
                <b>
                  {number.format(item.pickedUp)}/{number.format(item.dropped)}
                </b>
              </li>
            ))}
        </StatsPanel>
        <ExperienceTable tracks={snapshot.stats.xp} />
      </div>
      <section className={styles.footer}>
        <Toolbar
          end={
            <Button tone="line" onClick={() => setShowConsumables(true)}>
              {t('consumables')}
            </Button>
          }
        >
          <Button tone={snapshot.running ? 'stop' : 'go'} disabled={busy} onClick={() => void act(snapshot.running ? 'pause' : 'start')}>
            {t(snapshot.running ? 'pause' : snapshot.started ? 'resume' : 'start')}
          </Button>
          <Button tone="line" disabled={!snapshot.started || busy} onClick={() => void act('reset')}>
            {t('reset')}
          </Button>
          <span className={styles.status} data-recording={snapshot.running || undefined} role="status">
            {t(snapshot.running ? 'recording' : snapshot.started ? 'paused' : 'ready')}
          </span>
          <b title={t('ownGroup')}>
            {t('kills')} {number.format(snapshot.kills)}/{number.format(snapshot.groupKills)}
          </b>
          <time title={t('time')}>{duration(snapshot.elapsedMs)}</time>
        </Toolbar>
      </section>
      {!!snapshot.dropped && (
        <Notice tone="warn">
          {t('lost')} · {number.format(snapshot.dropped)}
        </Notice>
      )}
      {showConsumables && <Consumables client={client} items={snapshot.stats.items} onClose={() => setShowConsumables(false)} />}
    </>
  )
}

function StatsPanel({ title, valueLabel, empty, children }: { title: string; valueLabel: string; empty: boolean; children: ReactNode }) {
  const { t } = useContext(Text)
  return (
    <section className={styles.panel} aria-label={title}>
      <div className={styles.panelHeading}>
        <h2>{title}</h2>
        <small>{valueLabel}</small>
      </div>
      {empty && <Empty title={t('empty')} />}
      <ul className={styles.ratios}>{children}</ul>
    </section>
  )
}

function Contribution({ snapshot, client }: { snapshot: Snapshot; client: ClientInfo }) {
  const { language, t, number, percent } = useContext(Text)
  const self = client.game?.player
  const names = new Map<number, string>()
  for (const monster of snapshot.monsters) {
    for (const player of monster.rows) names.set(player.id, player.name)
  }
  if (self) names.set(self.id, self.name)
  const players = Array.from(names).sort(([a, first], [b, second]) =>
    a === self?.id ? -1 : b === self?.id ? 1 : first.localeCompare(second, language) || a - b,
  )

  return (
    <section className={`${styles.panel} ${styles.contribution}`} aria-labelledby="mobbing-contribution">
      <div className={styles.panelHeading}>
        <h2 id="mobbing-contribution">{t('contribution')}</h2>
      </div>
      {snapshot.monsters.length > 0 ? (
        <>
          <p className={styles.legend}>
            <span data-hit>
              <Icon name="star" />
              {t('hit')}
            </span>
            <span data-qualified>
              <Icon name="check" />
              {t('qualified')}
            </span>
          </p>
          <div className={styles.scroll} tabIndex={0} role="region" aria-label={t('contribution')}>
            <table className={styles.table + ' ' + styles.matrix}>
              <thead>
                <tr>
                  <th scope="col">{t('monster')}</th>
                  {players.map(([id, name]) => (
                    <th scope="col" key={id}>
                      {name}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {snapshot.monsters.map((monster) => {
                  const damage = new Map(monster.rows.map((row) => [row.id, row.damage]))
                  const hit = !!(self && damage.has(self.id))
                  return (
                    <tr key={monster.id + ':' + monster.vnum} data-defeated={monster.defeated || undefined}>
                      <th scope="row" data-hit={hit || undefined}>
                        {hit && (
                          <>
                            <Icon name="star" />
                            <span className={styles.srOnly}>{t('hit')}. </span>
                          </>
                        )}
                        <GameLabel
                          client={client}
                          kind="monster"
                          vnum={monster.vnum}
                          name={monster.name}
                          icon={monster.icon}
                          fallback={monster.id}
                        />
                        {monster.defeated && <small className={styles.defeated}>{t('defeated')}</small>}
                      </th>
                      {players.map(([id]) => {
                        const dealt = damage.get(id) ?? 0
                        const qualifies = monster.maxHp !== null && dealt * 100 >= monster.maxHp * 11
                        return (
                          <td key={id} title={t('damage') + ' · ' + number.format(dealt)} data-qualified={qualifies || undefined}>
                            {monster.maxHp ? percent.format(dealt / monster.maxHp) : dealt ? '—' : percent.format(0)}
                            {qualifies && (
                              <>
                                <Icon name="check" />
                                <span className={styles.srOnly}>. {t('qualified')}</span>
                              </>
                            )}
                          </td>
                        )
                      })}
                    </tr>
                  )
                })}
              </tbody>
            </table>
          </div>
        </>
      ) : (
        <Empty title={t('noHits')} />
      )}
    </section>
  )
}

function experienceAt(progress: Progress | null, percent: Intl.NumberFormat) {
  if (!progress) return '—'
  return progress.max ? '(' + progress.level + ') ' + percent.format(progress.xp / progress.max) : '(' + progress.level + ')'
}

function ExperienceTable({ tracks }: { tracks: Experience[] }) {
  const { t, number, percent } = useContext(Text)
  return (
    <section className={styles.panel} aria-labelledby="mobbing-xp">
      <div className={styles.panelHeading}>
        <h2 id="mobbing-xp">{t('experience')}</h2>
      </div>
      {tracks.some((track) => track.current) ? (
        <div className={styles.experience}>
          {tracks.map((track, i) => (
            <section key={i}>
              <h3>{t((['combat', 'job', 'hero'] as const)[i]!)}</h3>
              <dl className={styles.values}>
                <dt>{t('initial')}</dt>
                <dd>{experienceAt(track.start, percent)}</dd>
                <dt>{t('current')}</dt>
                <dd>{experienceAt(track.current, percent)}</dd>
                <dt>{t('gained')}</dt>
                <dd>
                  {track.current
                    ? (track.partial ? '≥ ' : '') + number.format(track.gained) + ' · ' + percent.format(track.levelProgress)
                    : '—'}
                </dd>
              </dl>
            </section>
          ))}
        </div>
      ) : (
        <Empty title={t('noXp')} />
      )}
    </section>
  )
}

interface ConsumableOptions {
  items: { item: number }[]
  enabled: number[]
}

function Consumables({ client, items, onClose }: { client: ClientInfo; items: ItemCount[]; onClose: () => void }) {
  const { t, number } = useContext(Text)
  const plugin = usePlugin()
  const dialog = useRef<HTMLDialogElement>(null)
  const [options, setOptions] = useState<ConsumableOptions>()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const used = items.filter((item) => item.used > 0)
  const loadOptions = useEffectEvent(() => plugin.call<ConsumableOptions>('consumables', undefined, client))
  useEffect(() => {
    dialog.current?.showModal()
  }, [])
  useEffect(() => {
    let active = true
    loadOptions().then(
      (found) => active && setOptions(found),
      (reason: unknown) => active && setError(errorText(reason)),
    )
    return () => {
      active = false
    }
  }, [plugin])

  const update = async (item: number, enabled: boolean) => {
    setBusy(true)
    setError('')
    try {
      const current = await plugin.call<number[]>('set-consumable', { item, enabled }, client)
      setOptions((previous) => previous && { ...previous, enabled: current })
    } catch (reason) {
      setError(errorText(reason))
    } finally {
      setBusy(false)
    }
  }

  return (
    <dialog ref={dialog} onClose={onClose} className={styles.dialog} aria-labelledby="mobbing-consumables">
      <Toolbar
        end={
          <Button tone="line" onClick={() => dialog.current?.close()}>
            {t('close')}
          </Button>
        }
      >
        <h2 id="mobbing-consumables">{t('consumables')}</h2>
      </Toolbar>
      <p className={styles.note}>{t('renewHint')}</p>
      {error && <Notice tone="bad">{error}</Notice>}
      {options ? (
        <ul className={styles.ratios}>
          {options.items.map(({ item }) => (
            <li key={item}>
              <label className={styles.toggle}>
                <GameLabel client={client} kind="item" vnum={item} name={null} />
                <Switch
                  checked={options.enabled.includes(item)}
                  disabled={busy}
                  onChange={(event) => void update(item, event.target.checked)}
                />
              </label>
            </li>
          ))}
        </ul>
      ) : (
        <Empty title={t('loading')} />
      )}
      {!!used.length && (
        <StatsPanel title={t('used')} valueLabel="" empty={false}>
          {used.map((item) => (
            <li key={item.vnum}>
              <GameLabel client={client} kind="item" vnum={item.vnum} name={item.name} />
              <b>{number.format(item.used)}</b>
            </li>
          ))}
        </StatsPanel>
      )}
    </dialog>
  )
}

type CatalogResult = { name: string; icon: number }
const catalog = new Map<string, Promise<CatalogResult | null>>()
const icons = new Map<string, Promise<string | null>>()

function GameLabel({
  client,
  kind,
  vnum,
  name,
  icon,
  fallback,
}: {
  client: ClientInfo
  kind: 'monster' | 'item'
  vnum: number | null
  name: string | null
  icon?: number | null
  fallback?: number
}) {
  const { t } = useContext(Text)
  const plugin = usePlugin()
  const [entry, setEntry] = useState<CatalogResult | null>()
  useEffect(() => {
    if (vnum === null || (name && icon)) return
    let active = true
    const key = `${client.id}:${kind}:${vnum}`
    let request = catalog.get(key)
    if (!request) {
      request = plugin.call<CatalogResult | null>(kind, vnum, client).catch(() => {
        catalog.delete(key)
        return null
      })
      catalog.set(key, request)
    }
    void request.then((found) => active && setEntry(found))
    return () => {
      active = false
    }
  }, [client, icon, kind, name, plugin, vnum])
  const sprite = icon || entry?.icon
  return (
    <span className={styles.gameLabel}>
      {!!sprite && <GameIcon key={sprite} client={client} icon={sprite} />}
      {name || entry?.name || `${t(kind)} #${vnum ?? fallback}`}
    </span>
  )
}

function GameIcon({ client, icon }: { client: ClientInfo; icon: number }) {
  const plugin = usePlugin()
  const [image, setImage] = useState<string | null>()
  useEffect(() => {
    if (image !== undefined) return
    let active = true
    const key = `${client.id}:${icon}`
    let request = icons.get(key)
    if (!request) {
      request = plugin.call<string | null>('icon', { icon }, client).catch(() => {
        icons.delete(key)
        return null
      })
      icons.set(key, request)
    }
    void request.then((url) => active && setImage(url))
    return () => {
      active = false
    }
  }, [client, icon, image, plugin])
  return image && <img className={styles.icon} src={image} alt="" width="20" height="20" />
}

export default definePlugin({ page: MobbingPage, window: MobbingWindow })
