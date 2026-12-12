import { definePlugin, usePlugin, usePluginEvents } from '@nosvibebot/plugin-sdk'
import { Button, Empty, Notice, Toolbar } from '@nosvibebot/ui'
import { useEffect, useState } from 'react'
import styles from './styles.module.css'

interface RowSnapshot {
  clientId: string
  characterName: string
  mapId: number
  playerX: number
  playerY: number
  recording: boolean
  loggedPackets: number
  phase: string
  lastError?: string
}

function Page() {
  const plugin = usePlugin()
  const [rows, setRows] = useState<RowSnapshot[]>()
  const [log, setLog] = useState<string[]>([])
  const [error, setError] = useState<string>()

  const loadLog = () =>
    plugin.call<string[]>('get_log').then(setLog, (e: Error) => setError(e.message))

  useEffect(() => {
    let active = true
    plugin.call<RowSnapshot[]>('overview').then(
      (res) => active && setRows(res),
      (e: Error) => active && setError(e.message),
    )
    plugin.call<string[]>('get_log').then(
      (lines) => active && setLog(lines),
      () => undefined,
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

  return (
    <div className={styles.page}>
      <Toolbar
        end={
          <div className={styles.actions}>
            <Button tone="line" onClick={loadLog}>
              Refresh log
            </Button>
            <Button
              tone="line"
              onClick={() => plugin.call<string[]>('clear_log').then(setLog, (e: Error) => setError(e.message))}
            >
              Clear log
            </Button>
          </div>
        }
      >
        <span className={styles.hint}>
          Saves Arena of Talents packets &amp; entity/skill dumps to <code>plugins/team-arena/data/team-arena.log</code>
        </span>
      </Toolbar>

      {error && <Notice tone="bad">{error}</Notice>}

      {rows.length === 0 ? (
        <Empty title="No connected characters">
          Inject NosVibeBOT into a game client, click Record before entering Arena of Talents, then play a match.
        </Empty>
      ) : (
        <div className={styles.frame}>
          <table className={styles.table}>
            <thead>
              <tr>
                <th>Character</th>
                <th>Status</th>
                <th>Map / Pos</th>
                <th>Logged</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => (
                <tr key={row.clientId}>
                  <th scope="row">{row.characterName}</th>
                  <td>
                    <span className={styles.state} data-on={row.recording || undefined}>
                      {row.phase}
                    </span>
                  </td>
                  <td className={styles.mono}>
                    {row.mapId} ({row.playerX}, {row.playerY})
                  </td>
                  <td className={styles.mono}>{row.loggedPackets}</td>
                  <td>
                    <div className={styles.actions}>
                      <Button
                        small
                        tone={row.recording ? 'stop' : 'go'}
                        onClick={() => run('toggle_record', { clientId: row.clientId })}
                      >
                        {row.recording ? 'Stop' : 'Record'}
                      </Button>
                      <Button
                        small
                        tone="line"
                        onClick={() =>
                          plugin
                            .call<string[]>('dump_now', { clientId: row.clientId })
                            .then(setLog, (e: Error) => setError(e.message))
                        }
                      >
                        Dump entities &amp; skills
                      </Button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      <section className={styles.logCard}>
        <h4>Recent log (last 80 lines)</h4>
        <pre className={styles.log}>{log.length > 0 ? log.join('\n') : 'No log entries yet.'}</pre>
      </section>
    </div>
  )
}

export default definePlugin({ page: Page })