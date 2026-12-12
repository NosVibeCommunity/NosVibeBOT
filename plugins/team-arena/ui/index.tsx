import { definePlugin, usePlugin, usePluginEvents } from '@nosvibebot/plugin-sdk'
import { Button, Empty, Field, Notice, Select, Switch, Toolbar } from '@nosvibebot/ui'
import { Fragment, useEffect, useState } from 'react'
import styles from './styles.module.css'

interface Config {
  added: boolean
  targetMatches: number
  autoEnterLobby: boolean
  attackWhenCalled: boolean
  actionDelayMs: number
}

interface RowSnapshot {
  clientId: string
  characterName: string
  mapId: number
  running: boolean
  queued: boolean
  inMatch: boolean
  matchesCompleted: number
  remainingToday?: number
  phase: string
  lastError?: string
  config: Config
}

function SettingsPanel({ row, onSave }: { row: RowSnapshot; onSave: (cfg: Config) => void }) {
  const cfg = row.config
  const patch = (next: Partial<Config>) => onSave({ ...cfg, ...next })

  return (
    <div className={styles.panel}>
      {row.lastError && <Notice tone="bad">{row.lastError}</Notice>}
      <div className={styles.grid}>
        <section className={styles.card}>
          <h4>Matches &amp; entry</h4>
          <label className={styles.row}>
            <span>Matches to run (0 = unlimited)</span>
            <Field
              type="number"
              min={0}
              max={50}
              mono
              className={styles.numInput}
              value={cfg.targetMatches}
              onChange={(e) => patch({ targetMatches: Math.max(0, Number(e.target.value) || 0) })}
            />
          </label>
          <label className={styles.row}>
            <span>Auto-enter Individual Arena via Time Circle</span>
            <Switch checked={cfg.autoEnterLobby} onChange={(e) => patch({ autoEnterLobby: e.target.checked })} />
          </label>
        </section>

        <section className={styles.card}>
          <h4>Combat &amp; timing</h4>
          <label className={styles.row}>
            <span>Basic attack when called into ring</span>
            <Switch checked={cfg.attackWhenCalled} onChange={(e) => patch({ attackWhenCalled: e.target.checked })} />
          </label>
          <label className={styles.row}>
            <span>Action delay (ms)</span>
            <Field
              type="number"
              min={300}
              max={5000}
              step={100}
              mono
              className={styles.numInput}
              value={cfg.actionDelayMs}
              onChange={(e) => patch({ actionDelayMs: Math.max(300, Number(e.target.value) || 900) })}
            />
          </label>
        </section>
      </div>
    </div>
  )
}

function Page() {
  const plugin = usePlugin()
  const [rows, setRows] = useState<RowSnapshot[]>()
  const [selectedToAdd, setSelectedToAdd] = useState('')
  const [expanded, setExpanded] = useState<string | null>(null)
  const [error, setError] = useState<string>()

  useEffect(() => {
    let active = true
    plugin.call<RowSnapshot[]>('overview').then(
      (res) => active && setRows(res),
      (e: Error) => active && setError(e.message),
    )
    return () => {
      active = false
    }
  }, [plugin])

  usePluginEvents<RowSnapshot[]>({}, setRows)

  const run = (method: string, params?: unknown) =>
    plugin.call<RowSnapshot[]>(method, params).then(
      (res) => {
        setRows(res)
        setError(undefined)
      },
      (e: Error) => setError(e.message),
    )

  if (rows === undefined) return null

  const addedRows = rows.filter((r) => r.config.added)
  const availableToAdd = rows.filter((r) => !r.config.added)
  const addId = availableToAdd.some((r) => r.clientId === selectedToAdd) ? selectedToAdd : (availableToAdd[0]?.clientId ?? '')
  const runningCount = addedRows.filter((r) => r.running).length

  return (
    <div className={styles.page}>
      <Toolbar
        end={
          <div className={styles.actions}>
            {addedRows.length > 0 && (
              <>
                <Button tone="go" disabled={runningCount === addedRows.length} onClick={() => run('set_all_running', { running: true })}>
                  Start all
                </Button>
                <Button tone="stop" disabled={runningCount === 0} onClick={() => run('set_all_running', { running: false })}>
                  Stop all
                </Button>
              </>
            )}
          </div>
        }
      >
        {availableToAdd.length > 0 ? (
          <div className={styles.addRow}>
            <Select value={addId} onChange={(e) => setSelectedToAdd(e.target.value)} aria-label="Character to add">
              {availableToAdd.map((r) => (
                <option key={r.clientId} value={r.clientId}>
                  {r.characterName}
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
            {addedRows.length === 0 ? 'No connected characters' : `${runningCount} of ${addedRows.length} active`}
          </span>
        )}
      </Toolbar>

      {error && <Notice tone="bad">{error}</Notice>}

      {addedRows.length === 0 ? (
        <Empty title="No characters added to Team Arena">
          {availableToAdd.length > 0
            ? 'Pick a character above and click "+ Add character" to run 5 Arena of Talents matches automatically.'
            : 'Inject NosVibeBOT into a game client first, then add it here.'}
        </Empty>
      ) : (
        <div className={styles.frame}>
          <table className={styles.table}>
            <thead>
              <tr>
                <th>Character</th>
                <th>Status</th>
                <th>Map</th>
                <th>Matches</th>
                <th>Left today</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {addedRows.map((row) => {
                const isOpen = expanded === row.clientId
                return (
                  <Fragment key={row.clientId}>
                    <tr>
                      <th scope="row">{row.characterName}</th>
                      <td>
                        <span className={styles.state} data-on={row.running || undefined}>
                          {row.phase}
                        </span>
                      </td>
                      <td className={styles.mono}>{row.mapId}</td>
                      <td className={styles.mono}>
                        {row.matchesCompleted} / {row.config.targetMatches || '∞'}
                      </td>
                      <td className={styles.mono}>{row.remainingToday ?? '—'}</td>
                      <td>
                        <div className={styles.actions}>
                          <Button
                            small
                            tone={row.running ? 'stop' : 'go'}
                            onClick={() => run(row.running ? 'stop' : 'start', { clientId: row.clientId })}
                          >
                            {row.running ? 'Stop' : 'Start'}
                          </Button>
                          <Button small tone="line" onClick={() => setExpanded(isOpen ? null : row.clientId)}>
                            {isOpen ? 'Hide' : 'Settings'}
                          </Button>
                          <Button small tone="line" onClick={() => run('reset_stats', { clientId: row.clientId })}>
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
                        <td colSpan={6} className={styles.panelCell}>
                          <SettingsPanel row={row} onSave={(config) => run('set_config', { clientId: row.clientId, config })} />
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
