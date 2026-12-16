import { definePlugin, usePlugin, usePluginEvents } from '@nosvibebot/plugin-sdk'
import { Button, Field, Notice, Select, Switch, Toolbar } from '@nosvibebot/ui'
import { useEffect, useRef, useState } from 'react'
import styles from './styles.module.css'

type EventCategory = 'combat' | 'raid' | 'pvp' | 'leveling'
type FilterMode = 'all' | 'alerts' | 'active'

interface Config {
  server: string
  timezoneMode: string
  timezoneOffsetMinutes: number
  desktopToast: boolean
  soundEnabled: boolean
  remind15m: boolean
  remind5m: boolean
  remind1m: boolean
  remindStart: boolean
  eventAlerts: Record<string, boolean>
  hourlyIcEvent: boolean
}

interface AlertEntry {
  id: number
  eventId: string
  eventName: string
  leadMinutes: number
  channels: string
  title: string
  body: string
  firedAtUnix: number
}

interface EventStatusView {
  id: string
  name: string
  category: EventCategory
  note: string
  alertEnabled: boolean
  active: boolean
  activeChannels: string | null
  endsAtUnix: number | null
  endsInSecs: number | null
  nextStartUnix: number
  startsInSecs: number
  nextServerTime: string
  nextChannels: string
  weekendOnly: boolean
}

interface OverviewSnapshot {
  nowUnix: number
  serverTimeText: string
  serverTzLabel: string
  serverOffsetMinutes: number
  config: Config
  events: EventStatusView[]
  recentAlerts: AlertEntry[]
  lastAlertId: number
}

const SERVERS = ['EU-Dragonveil', 'EU-Undercity', 'Event Server']

const UTC_OFFSETS = Array.from({ length: 25 }, (_, i) => (i - 12) * 60)

function formatCountdown(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs))
  const days = Math.floor(s / 86400)
  const hours = Math.floor((s % 86400) / 3600)
  const mins = Math.floor((s % 3600) / 60)
  const secs = s % 60
  const pad = (n: number) => String(n).padStart(2, '0')
  if (days > 0) {
    return `${days}d ${pad(hours)}:${pad(mins)}:${pad(secs)}`
  }
  return `${pad(hours)}:${pad(mins)}:${pad(secs)}`
}

function formatOffsetLabel(offsetMinutes: number): string {
  const sign = offsetMinutes >= 0 ? '+' : '-'
  const abs = Math.abs(offsetMinutes)
  const h = Math.floor(abs / 60)
  const m = abs % 60
  return m === 0 ? `UTC${sign}${h}` : `UTC${sign}${h}:${String(m).padStart(2, '0')}`
}

function formatDisplayTime(unixSecs: number, cfg: Config, serverOffsetMinutes: number, withSeconds = false): string {
  if (cfg.timezoneMode === 'auto') {
    const d = new Date(unixSecs * 1000)
    return d.toLocaleTimeString([], {
      hour: '2-digit',
      minute: '2-digit',
      second: withSeconds ? '2-digit' : undefined,
      hour12: false,
    })
  }
  const offset = cfg.timezoneMode === 'server' ? serverOffsetMinutes : cfg.timezoneOffsetMinutes
  const local = unixSecs + offset * 60
  const mod = ((local % 86400) + 86400) % 86400
  const h = Math.floor(mod / 3600)
  const m = Math.floor((mod % 3600) / 60)
  const s = mod % 60
  const pad = (n: number) => String(n).padStart(2, '0')
  return withSeconds ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(h)}:${pad(m)}`
}

function displayTzLabel(cfg: Config, serverTzLabel: string): string {
  if (cfg.timezoneMode === 'auto') {
    try {
      return Intl.DateTimeFormat().resolvedOptions().timeZone || 'Local'
    } catch {
      return 'Local'
    }
  }
  if (cfg.timezoneMode === 'server') {
    return serverTzLabel
  }
  return formatOffsetLabel(cfg.timezoneOffsetMinutes)
}

function playGentleChime(): void {
  try {
    const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext
    if (!AudioCtx) return
    const ctx = new AudioCtx()
    const now = ctx.currentTime
    for (const [freq, delay] of [
      [587.33, 0],
      [880.0, 0.14],
    ] as const) {
      const osc = ctx.createOscillator()
      const gain = ctx.createGain()
      osc.type = 'sine'
      osc.frequency.setValueAtTime(freq, now + delay)
      gain.gain.setValueAtTime(0.0001, now + delay)
      gain.gain.exponentialRampToValueAtTime(0.14, now + delay + 0.02)
      gain.gain.exponentialRampToValueAtTime(0.0001, now + delay + 0.35)
      osc.connect(gain)
      gain.connect(ctx.destination)
      osc.start(now + delay)
      osc.stop(now + delay + 0.36)
    }
    window.setTimeout(() => void ctx.close(), 900)
  } catch {
    // Ignore audio restrictions in embedded webviews.
  }
}

function categoryLabel(cat: EventCategory): string {
  switch (cat) {
    case 'combat':
      return 'Combat'
    case 'raid':
      return 'Raid'
    case 'pvp':
      return 'PvP'
    case 'leveling':
      return 'Leveling'
  }
}

function Page() {
  const plugin = usePlugin()
  const [snap, setSnap] = useState<OverviewSnapshot>()
  const [error, setError] = useState<string>()
  const [filter, setFilter] = useState<FilterMode>('all')
  const [customServerMode, setCustomServerMode] = useState(false)
  const [customServerDraft, setCustomServerDraft] = useState('')
  const seenAlertId = useRef<number | null>(null)

  useEffect(() => {
    let active = true
    plugin.call<OverviewSnapshot>('overview').then(
      (res) => {
        if (!active) return
        seenAlertId.current = res.lastAlertId
        setSnap(res)
      },
      (e: Error) => active && setError(e.message),
    )
    return () => {
      active = false
    }
  }, [plugin])

  usePluginEvents<OverviewSnapshot>({}, (next) => {
    if (seenAlertId.current !== null && next.lastAlertId > seenAlertId.current) {
      // If desktop toast is off, play an in-app chime when sound is enabled.
      if (!next.config.desktopToast && next.config.soundEnabled) {
        playGentleChime()
      }
    }
    seenAlertId.current = next.lastAlertId
    setSnap(next)
  })

  if (!snap) return null

  const call = (method: string, params?: unknown) =>
    plugin.call<OverviewSnapshot>(method, params).then(
      (res) => {
        setSnap(res)
        setError(undefined)
      },
      (e: Error) => setError(e.message),
    )

  const cfg = snap.config
  const saveCfg = (patch: Partial<Config>) => call('set_config', { config: { ...cfg, ...patch } })
  const toggleEventAlert = (eventId: string, enabled: boolean) => saveCfg({ eventAlerts: { ...cfg.eventAlerts, [eventId]: enabled } })

  const tzSelectValue = cfg.timezoneMode === 'custom' ? `utc:${cfg.timezoneOffsetMinutes}` : cfg.timezoneMode

  const onTzChange = (raw: string) => {
    if (raw === 'auto' || raw === 'server') {
      saveCfg({ timezoneMode: raw })
    } else if (raw.startsWith('utc:')) {
      const mins = Number(raw.slice(4))
      if (!Number.isNaN(mins)) {
        saveCfg({ timezoneMode: 'custom', timezoneOffsetMinutes: mins })
      }
    }
  }

  const visibleEvents = snap.events.filter((ev) => {
    if (filter === 'alerts') return ev.alertEnabled
    if (filter === 'active') return ev.active
    return true
  })

  const latestAlert = snap.recentAlerts[0]
  const yourTimeNow = formatDisplayTime(snap.nowUnix, cfg, snap.serverOffsetMinutes, true)
  const yourTzName = displayTzLabel(cfg, snap.serverTzLabel)

  return (
    <div className={styles.page}>
      <Toolbar
        end={
          <div className={styles.actions}>
            <Button
              small
              tone="line"
              onClick={() => {
                if (!cfg.desktopToast && cfg.soundEnabled) {
                  playGentleChime()
                }
                call('test_notification')
              }}
            >
              Test alert
            </Button>
          </div>
        }
      >
        <div className={styles.clocks}>
          <span className={styles.clockChip}>
            <span className={styles.clockLabel}>Server ({snap.serverTzLabel})</span>
            <strong className={styles.mono}>{snap.serverTimeText}</strong>
          </span>
          <span className={styles.clockChip}>
            <span className={styles.clockLabel}>Your time ({yourTzName})</span>
            <strong className={styles.mono}>{yourTimeNow}</strong>
          </span>
        </div>
      </Toolbar>

      {error && <Notice tone="bad">{error}</Notice>}

      {latestAlert && (
        <Notice tone="go">
          <div className={styles.alertBanner}>
            <span>
              <strong>{latestAlert.title}</strong> — {latestAlert.body}
            </span>
            <Button small tone="line" onClick={() => call('clear_alerts')}>
              Dismiss
            </Button>
          </div>
        </Notice>
      )}

      <div className={styles.grid}>
        <section className={styles.card}>
          <h4>Server &amp; Timezone</h4>
          <label className={styles.row}>
         <span>Server</span>
         <Select
           className={styles.select}
           value={customServerMode || !SERVERS.includes(cfg.server) ? '__custom__' : cfg.server}
           onChange={(e) => {
             if (e.target.value === '__custom__') {
               setCustomServerMode(true)
               setCustomServerDraft(SERVERS.includes(cfg.server) ? '' : cfg.server)
             } else {
               setCustomServerMode(false)
               saveCfg({ server: e.target.value })
             }
           }}
         >
           {SERVERS.map((srv) => (
             <option key={srv} value={srv}>
               {srv}
             </option>
           ))}
           <option value="__custom__">
             {!SERVERS.includes(cfg.server) && cfg.server ? `Custom (${cfg.server})` : 'Custom…'}
           </option>
         </Select>
       </label>
       {(customServerMode || !SERVERS.includes(cfg.server)) && (
         <div className={styles.row}>
           <span>Custom server name</span>
           <div className={styles.customServerRow}>
             <Field
               className={styles.customServerInput}
               placeholder="e.g. FrosTale"
               value={customServerDraft || (SERVERS.includes(cfg.server) ? '' : cfg.server)}
               onChange={(e) => setCustomServerDraft(e.target.value)}
               onKeyDown={(e) => {
                 if (e.key === 'Enter' && customServerDraft.trim()) {
                   saveCfg({ server: customServerDraft.trim() })
                   setCustomServerMode(false)
                 }
               }}
             />
             <Button
               small
               tone="line"
               disabled={!customServerDraft.trim()}
               onClick={() => {
                 if (!customServerDraft.trim()) return
                 saveCfg({ server: customServerDraft.trim() })
                 setCustomServerMode(false)
               }}
             >
               Apply
             </Button>
           </div>
         </div>
       )}
          <label className={styles.row}>
            <span>Display timezone</span>
            <Select className={styles.select} value={tzSelectValue} onChange={(e) => onTzChange(e.target.value)}>
              <option value="auto">Auto (PC local time)</option>
              <option value="server">Server time ({snap.serverTzLabel})</option>
              {UTC_OFFSETS.map((mins) => (
                <option key={mins} value={`utc:${mins}`}>
                  {formatOffsetLabel(mins)}
                </option>
              ))}
            </Select>
          </label>
          <label className={styles.row}>
         <span>Hourly Instant Combat event (every hour)</span>
         <Switch
           checked={cfg.hourlyIcEvent}
           onChange={(e) => saveCfg({ hourlyIcEvent: e.target.checked })}
         />
       </label>
          <span className={styles.hint}>
            Runs in the background without injecting any game client. Server schedule automatically tracks CET/CEST daylight saving.
          </span>
        </section>

        <section className={styles.card}>
          <h4>Reminders &amp; Notifications</h4>
          <div className={styles.leadGrid}>
            <label className={styles.checkItem}>
              <Switch checked={cfg.remind15m} onChange={(e) => saveCfg({ remind15m: e.target.checked })} />
              <span>15 min before</span>
            </label>
            <label className={styles.checkItem}>
              <Switch checked={cfg.remind5m} onChange={(e) => saveCfg({ remind5m: e.target.checked })} />
              <span>5 min before</span>
            </label>
            <label className={styles.checkItem}>
              <Switch checked={cfg.remind1m} onChange={(e) => saveCfg({ remind1m: e.target.checked })} />
              <span>1 min before</span>
            </label>
            <label className={styles.checkItem}>
              <Switch checked={cfg.remindStart} onChange={(e) => saveCfg({ remindStart: e.target.checked })} />
              <span>At start</span>
            </label>
          </div>
          <div className={styles.divider} />
          <label className={styles.row}>
            <span>Windows desktop toast (works in tray &amp; games)</span>
            <Switch checked={cfg.desktopToast} onChange={(e) => saveCfg({ desktopToast: e.target.checked })} />
          </label>
          <label className={styles.row}>
            <span>Notification sound</span>
            <Switch checked={cfg.soundEnabled} onChange={(e) => saveCfg({ soundEnabled: e.target.checked })} />
          </label>
        </section>
      </div>

      <section className={styles.card}>
        <div className={styles.tableHeader}>
          <h4>Periodic events ({visibleEvents.length})</h4>
          <div className={styles.filters}>
            {(['all', 'alerts', 'active'] as const).map((mode) => (
              <Button key={mode} small tone={filter === mode ? 'go' : 'line'} onClick={() => setFilter(mode)}>
                {mode === 'all' ? 'All' : mode === 'alerts' ? 'Alerts only' : 'Live now'}
              </Button>
            ))}
          </div>
        </div>

        <div className={styles.tableWrap}>
          <table className={styles.table}>
            <thead>
              <tr>
                <th>Alert</th>
                <th>Event</th>
                <th>Channels</th>
                <th>Next (Server)</th>
                <th>Your time</th>
                <th>Countdown</th>
              </tr>
            </thead>
            <tbody>
              {visibleEvents.map((ev) => {
                const soon = !ev.active && ev.startsInSecs <= 900
                const localStart = formatDisplayTime(ev.nextStartUnix, cfg, snap.serverOffsetMinutes)
                return (
                  <tr key={ev.id} className={ev.active ? styles.rowLive : undefined}>
                    <td>
                      <Switch
                        checked={ev.alertEnabled}
                        onChange={(e) => toggleEventAlert(ev.id, e.target.checked)}
                        aria-label={`Alert for ${ev.name}`}
                      />
                    </td>
                    <th scope="row">
                      <div className={styles.eventTitle}>
                        <span>{ev.name}</span>
                        <span className={styles.catBadge} data-cat={ev.category}>
                          {categoryLabel(ev.category)}
                        </span>
                        {ev.weekendOnly && <span className={styles.weekendBadge}>Weekend</span>}
                      </div>
                      <small className={styles.sub}>{ev.note}</small>
                    </th>
                    <td className={styles.mono}>{ev.active && ev.activeChannels ? ev.activeChannels : ev.nextChannels}</td>
                    <td className={styles.mono}>{ev.nextServerTime}</td>
                    <td className={styles.mono}>{localStart}</td>
                    <td>
                      {ev.active ? (
                        <div className={styles.liveWrap}>
                          <span className={styles.livePill}>LIVE</span>
                          {ev.endsInSecs !== null && <span className={styles.endsText}>ends in {formatCountdown(ev.endsInSecs)}</span>}
                        </div>
                      ) : (
                        <span className={styles.countdown} data-soon={soon || undefined}>
                          {formatCountdown(ev.startsInSecs)}
                        </span>
                      )}
                    </td>
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  )
}

export default definePlugin({ page: Page })
