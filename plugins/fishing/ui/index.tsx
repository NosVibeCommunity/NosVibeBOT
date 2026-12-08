import { definePlugin, usePlugin, usePluginEvents } from '@nosvibebot/plugin-sdk'
import { Button, Empty, Field, Notice, Select, Switch, Toolbar } from '@nosvibebot/ui'
import { Fragment, useEffect, useState } from 'react'
import styles from './styles.module.css'

interface Config {
  added: boolean
  useFishLine: boolean
  useExpBuff: boolean
  autoCraftBait: boolean
  proactiveBait: boolean
  useProBait: boolean
  stopOnMoveOrTp: boolean
  reactionDelayMs: number
  skillDelayMs: number
}

interface RowSnapshot {
  clientId: string
  characterName: string
  mapName: string
  running: boolean
  spReady: boolean
  haveBait: boolean
  baitCount: number
  phase: string
  casts: number
  normalBites: number
  legendaryBites: number
  baitCrafted: number
  elapsedMs: number
  lastError?: string
  config: Config
}

function formatDuration(ms: number): string {
  const secs = Math.floor(ms / 1000)
  const h = Math.floor(secs / 3600)
  const m = Math.floor((secs % 3600) / 60)
  const s = secs % 60
  const two = (n: number) => String(n).padStart(2, '0')
  return h > 0 ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`
}

function useNow(ticking: boolean): number {
  const [now, setNow] = useState(Date.now)
  useEffect(() => {
    if (!ticking) return
    const timer = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(timer)
  }, [ticking])
  return now
}

function CharacterSettingsPanel({
  row,
  onSave,
}: {
  row: RowSnapshot
  onSave: (cfg: Config) => void
}) {
  const cfg = row.config
  const patch = (next: Partial<Config>) => onSave({ ...cfg, ...next })

  return (
    <div className={styles.panel}>
      {row.lastError && <Notice tone="bad">{row.lastError}</Notice>}
      {!row.spReady && !row.running && (
        <Notice tone="bad">
          Fishing Specialist Card skills (Cast / Reel) are not active on this character.
        </Notice>
      )}

      <div className={styles.grid}>
        <section className={styles.card}>
          <h4>Fishing SP skills</h4>
          <label className={styles.row}>
            <span>Fishing Line buff (Lv 25+)</span>
            <Switch
              checked={cfg.useFishLine}
              onChange={(e) => patch({ useFishLine: e.target.checked })}
            />
          </label>
          <label className={styles.row}>
            <span>EXP buff (Lv 25–49)</span>
            <Switch
              checked={cfg.useExpBuff}
              onChange={(e) => patch({ useExpBuff: e.target.checked })}
            />
          </label>
          <label className={styles.row}>
            <span>Auto-craft bait (Make Bait)</span>
            <Switch
              checked={cfg.autoCraftBait}
              onChange={(e) => patch({ autoCraftBait: e.target.checked })}
            />
          </label>
          <label className={styles.row}>
            <span>Craft bait proactively when off cooldown</span>
            <Switch
              checked={cfg.proactiveBait}
              disabled={!cfg.autoCraftBait}
              onChange={(e) => patch({ proactiveBait: e.target.checked })}
            />
          </label>
          <label className={styles.row}>
            <span>Use Pro Bait (Lv 45+)</span>
            <Switch
              checked={cfg.useProBait}
              onChange={(e) => patch({ useProBait: e.target.checked })}
            />
          </label>
        </section>

        <section className={styles.card}>
          <h4>Timing & safety</h4>
          <label className={styles.row}>
            <span>Reaction delay (ms)</span>
            <Field
              type="number"
              min={200}
              max={5000}
              step={100}
              mono
              className={styles.numInput}
              value={cfg.reactionDelayMs}
              onChange={(e) =>
                patch({ reactionDelayMs: Math.max(200, Number(e.target.value) || 1000) })
              }
            />
          </label>
          <label className={styles.row}>
            <span>Buff skill delay (ms)</span>
            <Field
              type="number"
              min={500}
              max={5000}
              step={100}
              mono
              className={styles.numInput}
              value={cfg.skillDelayMs}
              onChange={(e) =>
                patch({ skillDelayMs: Math.max(500, Number(e.target.value) || 2000) })
              }
            />
          </label>
          <label className={styles.row}>
            <span>Stop on teleport or map change</span>
            <Switch
              checked={cfg.stopOnMoveOrTp}
              onChange={(e) => patch({ stopOnMoveOrTp: e.target.checked })}
            />
          </label>
          <div className={styles.row}>
            <span>Bait in bag (vnum 2614)</span>
            <span className={styles.mono}>{row.baitCount}</span>
          </div>
          <div className={styles.row}>
            <span>Bait crafted this session</span>
            <span className={styles.mono}>{row.baitCrafted}</span>
          </div>
        </section>
      </div>
    </div>
  )
}

function Page() {
  const plugin = usePlugin()
  const [state, setState] = useState<{ rows: RowSnapshot[]; at: number }>()
  const [selectedToAdd, setSelectedToAdd] = useState('')
  const [expanded, setExpanded] = useState<string | null>(null)
  const [error, setError] = useState<string>()

  const show = (rows: RowSnapshot[]) => {
    setState({ rows, at: Date.now() })
    setError(undefined)
  }

  useEffect(() => {
    let active = true
    plugin.call<RowSnapshot[]>('overview').then(
      (res) => active && show(res),
      (e: Error) => active && setError(e.message),
    )
    return () => {
      active = false
    }
  }, [plugin])

  usePluginEvents<RowSnapshot[]>({}, show)

  const run = (method: string, params?: unknown) =>
    plugin.call<RowSnapshot[]>(method, params).then(show, (e: Error) => setError(e.message))

  const rows = state?.rows
  const addedRows = rows?.filter((r) => r.config.added) ?? []
  const anyRunning = addedRows.some((r) => r.running)
  const now = useNow(anyRunning)

  if (rows === undefined) return null

  const availableToAdd = rows.filter((r) => !r.config.added)
  const addId = availableToAdd.some((r) => r.clientId === selectedToAdd)
    ? selectedToAdd
    : (availableToAdd[0]?.clientId ?? '')
  const runningCount = addedRows.filter((r) => r.running).length

  return (
    <div className={styles.page}>
      <Toolbar
        end={
          <div className={styles.actions}>
            <Button tone="line" onClick={() => run('overview')}>
              Refresh
            </Button>
            {addedRows.length > 0 && (
              <>
                <Button
                  tone="go"
                  disabled={runningCount === addedRows.length}
                  onClick={() => run('set_all_running', { running: true })}
                >
                  Start all
                </Button>
                <Button
                  tone="stop"
                  disabled={runningCount === 0}
                  onClick={() => run('set_all_running', { running: false })}
                >
                  Stop all
                </Button>
              </>
            )}
          </div>
        }
      >
        {availableToAdd.length > 0 ? (
          <div className={styles.addRow}>
            <Select
              value={addId}
              onChange={(e) => setSelectedToAdd(e.target.value)}
              aria-label="Character to add"
            >
              {availableToAdd.map((r) => (
                <option key={r.clientId} value={r.clientId}>
                  {r.characterName} · {r.mapName}
                </option>
              ))}
            </Select>
            <Button
              tone="line"
              onClick={() => {
                if (!addId) return
                run('add_character', { clientId: addId })
                setExpanded(addId)
              }}
            >
              + Add character
            </Button>
          </div>
        ) : (
          <span className={styles.state} data-on={runningCount > 0 || undefined}>
            {addedRows.length === 0
              ? 'No connected characters'
              : `${runningCount} of ${addedRows.length} fishing`}
          </span>
        )}
      </Toolbar>

      {error && <Notice tone="bad">{error}</Notice>}

      {addedRows.length === 0 ? (
        <Empty title="No characters added to Fishing">
          {availableToAdd.length > 0
            ? 'Pick a character above and click "+ Add character" to track its bait and run Fishing SP automation.'
            : 'Inject NosVibeBOT into a game client first, then add it here.'}
        </Empty>
      ) : (
        <div className={styles.frame}>
          <table className={styles.table}>
            <thead>
              <tr>
                <th>Character</th>
                <th>Status</th>
                <th>Bait</th>
                <th>Casts</th>
                <th>Fish</th>
                <th>Time</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {addedRows.map((row) => {
                const isOpen = expanded === row.clientId
                const elapsed =
                  row.elapsedMs + (row.running && state ? Math.max(0, now - state.at) : 0)
                return (
                  <Fragment key={row.clientId}>
                    <tr>
                      <th scope="row">
                        <div>{row.characterName}</div>
                        <small className={styles.sub}>{row.mapName}</small>
                      </th>
                      <td>
                        <span className={styles.state} data-on={row.running || undefined}>
                          {row.phase}
                        </span>
                      </td>
                      <td className={styles.mono} data-bad={row.baitCount === 0 || undefined}>
                        {row.baitCount}
                      </td>
                      <td className={styles.mono}>{row.casts}</td>
                      <td className={styles.mono}>
                        {row.normalBites}
                        {row.legendaryBites > 0 && (
                          <span className={styles.legendary}> · ★ {row.legendaryBites}</span>
                        )}
                      </td>
                      <td className={styles.mono}>{formatDuration(elapsed)}</td>
                      <td>
                        <div className={styles.actions}>
                          <Button
                            small
                            tone={row.running ? 'stop' : 'go'}
                            onClick={() => run(row.running ? 'stop' : 'start', { clientId: row.clientId })}
                          >
                            {row.running ? 'Stop' : 'Start'}
                          </Button>
                          <Button
                            small
                            tone="line"
                            onClick={() => setExpanded(isOpen ? null : row.clientId)}
                          >
                            {isOpen ? 'Hide' : 'Settings'}
                          </Button>
                          <Button
                            small
                            tone="line"
                            disabled={row.casts === 0 && row.elapsedMs === 0}
                            onClick={() => run('reset_stats', { clientId: row.clientId })}
                          >
                            Reset
                          </Button>
                          <Button
                            small
                            onClick={() => {
                              if (isOpen) setExpanded(null)
                              run('remove_character', { clientId: row.clientId })
                            }}
                          >
                            Remove
                          </Button>
                        </div>
                      </td>
                    </tr>
                    {isOpen && (
                      <tr>
                        <td colSpan={7} className={styles.panelCell}>
                          <CharacterSettingsPanel
                            row={row}
                            onSave={(config) => run('set_config', { clientId: row.clientId, config })}
                          />
                        </td>
                      </tr>
                    )}
                  </Fragment>
                )
              })}
            </tbody>
          </table>
        </div>
      )}
    </div>
  )
}

export default definePlugin({ page: Page })