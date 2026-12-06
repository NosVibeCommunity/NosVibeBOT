import { type CharacterProps, definePlugin, usePlugin, usePluginEvents } from '@nosvibebot/plugin-sdk'
import { Button, Empty, Field, Notice, Select, Switch, Toolbar } from '@nosvibebot/ui'
import { useEffect, useState } from 'react'
import styles from './styles.module.css'

interface Config {
  level: number
  targetRounds: number
  unlimited: boolean
  humanTime: boolean
}

interface LiveSnapshot {
  clientId: string
  characterName: string
  running: boolean
  phase: string
  visible: boolean
  status: number
  points: number
  requiredPoints: number
  hp: number
  productionPoints: number
  playedRounds: number
  failures: number
  config: Config
  lastError?: string
}

const DEFAULT_CONFIG: Config = { level: 5, targetRounds: 20, unlimited: false, humanTime: false }

function Mark({ client }: CharacterProps) {
  const plugin = usePlugin()
  const [snap, setSnap] = useState<LiveSnapshot>()
  const watched = client.game ? `${client.id} ${client.game.player.id}` : client.id

  useEffect(() => {
    let active = true
    plugin
      .call<LiveSnapshot>('get_state', undefined, client)
      .then((res) => active && setSnap(res))
      .catch(() => {})
    return () => {
      active = false
    }
    // `watched` covers everything about `client` that changes which character is shown.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [plugin, watched])

  usePluginEvents<LiveSnapshot>({ clientId: client.id }, setSnap)

  if (!snap?.running) return null
  return (
    <span className={styles.mark}>
      {snap.playedRounds}/{snap.config.unlimited ? '∞' : snap.config.targetRounds}
    </span>
  )
}

function Tab({ client }: CharacterProps) {
  const plugin = usePlugin()
  const [snap, setSnap] = useState<LiveSnapshot>()
  const [error, setError] = useState<string>()
  const watched = client.game ? `${client.id} ${client.game.player.id}` : client.id

  useEffect(() => {
    let active = true
    plugin.call<LiveSnapshot>('get_state', undefined, client).then(
      (res) => active && setSnap(res),
      (e: Error) => active && setError(e.message),
    )
    return () => {
      active = false
    }
    // `watched` covers everything about `client` that changes which character is shown.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [plugin, watched])

  usePluginEvents<LiveSnapshot>({ clientId: client.id }, setSnap)

  const runCmd = (method: string, params?: unknown) =>
    plugin.call<LiveSnapshot>(method, params, client).then(
      (res) => {
        setSnap(res)
        setError(undefined)
      },
      (e: Error) => setError(e.message),
    )

  const cfg = snap?.config ?? DEFAULT_CONFIG
  const pct = snap && snap.requiredPoints > 0 ? Math.min(100, (snap.points / snap.requiredPoints) * 100) : 0

  return (
    <div className={styles.tab}>
      <Toolbar
        end={
          <Button tone={snap?.running ? 'stop' : 'go'} onClick={() => runCmd(snap?.running ? 'stop' : 'start')}>
            {snap?.running ? 'Stop Fish Pond' : 'Start Fish Pond'}
          </Button>
        }
      >
        <span className={styles.status} data-on={snap?.running || undefined}>
          {snap?.phase || 'Idle'}
        </span>
      </Toolbar>

      {(error || snap?.lastError) && <Notice tone="bad">{error ?? snap?.lastError}</Notice>}

      <div className={styles.grid}>
        <section className={styles.card}>
          <h4>Settings</h4>
          <label className={styles.row}>
            <span>Reward level</span>
            <Select
              value={cfg.level}
              onChange={(e) => runCmd('set_config', { ...cfg, level: Number(e.target.value) })}
              aria-label="Reward level"
            >
              {[1, 2, 3, 4, 5].map((lv) => (
                <option key={lv} value={lv}>
                  Level {lv}
                </option>
              ))}
            </Select>
          </label>
          <label className={styles.row}>
            <span>Rounds</span>
            <Field
              type="number"
              min={1}
              max={999}
              mono
              disabled={cfg.unlimited}
              className={styles.roundsInput}
              value={cfg.targetRounds}
              onChange={(e) =>
                runCmd('set_config', { ...cfg, targetRounds: Math.max(1, Number(e.target.value) || 1) })
              }
            />
          </label>
          <label className={styles.row}>
            <span>Play until out of points (Max)</span>
            <Switch
              checked={cfg.unlimited}
              onChange={(e) => runCmd('set_config', { ...cfg, unlimited: e.target.checked })}
            />
          </label>
          <label className={styles.row}>
            <span>Human timing</span>
            <Switch
              checked={cfg.humanTime}
              onChange={(e) => runCmd('set_config', { ...cfg, humanTime: e.target.checked })}
            />
          </label>
        </section>

        <section className={styles.card}>
          <h4>Live state</h4>
          <div className={styles.row}>
            <span>Points</span>
            <strong>
              {snap?.points ?? 0} / {snap?.requiredPoints ?? 20000}
            </strong>
          </div>
          <div className={styles.bar}>
            <div className={styles.fill} style={{ width: `${pct}%` }} />
          </div>
          <div className={styles.row}>
            <span>Rounds</span>
            <strong>
              {snap?.playedRounds ?? 0} / {cfg.unlimited ? '∞' : cfg.targetRounds}
            </strong>
          </div>
          <div className={styles.row}>
            <span>Failures</span>
            <strong>{snap?.failures ?? 0}</strong>
          </div>
          <div className={styles.row}>
            <span>HP</span>
            <strong>{snap?.hp ?? 0}</strong>
          </div>
          <div className={styles.row}>
            <span>Production points</span>
            <strong>{snap?.productionPoints ?? 0}</strong>
          </div>
        </section>
      </div>
    </div>
  )
}

function Page() {
  const plugin = usePlugin()
  const [rows, setRows] = useState<LiveSnapshot[]>()
  const [error, setError] = useState<string>()

  useEffect(() => {
    let active = true
    plugin.call<LiveSnapshot[]>('overview').then(
      (res) => active && setRows(res),
      (e: Error) => active && setError(e.message),
    )
    return () => {
      active = false
    }
  }, [plugin])

  usePluginEvents<LiveSnapshot[]>({}, setRows)

  const toggle = (row: LiveSnapshot) =>
    plugin.call<LiveSnapshot>(row.running ? 'stop' : 'start', { clientId: row.clientId }).then(
      () => setError(undefined),
      (e: Error) => setError(e.message),
    )

  const stopAll = () =>
    plugin.call<LiveSnapshot[]>('stop_all').then(
      (res) => {
        setRows(res)
        setError(undefined)
      },
      (e: Error) => setError(e.message),
    )

  if (rows === undefined) return null
  if (rows.length === 0) {
    return <Empty title="No connected characters">Inject NosVibeBOT into a game client to manage minigames here.</Empty>
  }

  const anyRunning = rows.some((r) => r.running)

  return (
    <div className={styles.tab}>
      <Toolbar
        end={
          <Button tone="stop" disabled={!anyRunning} onClick={stopAll}>
            Stop all
          </Button>
        }
      >
        <span className={styles.status} data-on={anyRunning || undefined}>
          {rows.filter((r) => r.running).length} of {rows.length} running
        </span>
      </Toolbar>

      {error && <Notice tone="bad">{error}</Notice>}

      <div className={styles.frame}>
        <table className={styles.table}>
          <thead>
            <tr>
              <th>Character</th>
              <th>Status</th>
              <th>Points</th>
              <th>Rounds</th>
              <th>HP</th>
              <th>Prod. points</th>
              <th>Action</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.clientId}>
                <th scope="row">{row.characterName}</th>
                <td>{row.phase || 'Idle'}</td>
                <td className={styles.mono}>
                  {row.points} / {row.requiredPoints}
                </td>
                <td className={styles.mono}>
                  {row.playedRounds} / {row.config.unlimited ? '∞' : row.config.targetRounds}
                </td>
                <td className={styles.mono}>{row.hp}</td>
                <td className={styles.mono}>{row.productionPoints}</td>
                <td>
                  <Button small tone={row.running ? 'stop' : 'go'} onClick={() => toggle(row)}>
                    {row.running ? 'Stop' : 'Start'}
                  </Button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  )
}

export default definePlugin({
  page: Page,
  characterTab: { Tab, Mark },
})