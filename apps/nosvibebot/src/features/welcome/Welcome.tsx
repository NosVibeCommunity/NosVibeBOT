import { useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef, useState } from 'react'
import { Switch } from '@nosvibebot/ui'
import { commands } from '../../bridge/commands.ts'
import type { SettingsView, UpdateChannel } from '../../protocol.ts'
import { CHANNELS, useUpdates } from '../../shared/updates.ts'
import logo from '../../shell/brand/logo.png'
import './welcome.css'

/** How long the dev version is looked for before the app opens anyway: the player is never kept out of the app. */
const GIVE_UP_MS = 20_000

/**
 * The first start of NosVibeBOT, in place of the app: which version the player wants (the
 * only thing that must be answered), then a few things that may be. `onDone` opens the app.
 */
export function Welcome({ settings, onDone }: { settings: SettingsView; onDone: () => void }) {
  const queries = useQueryClient()
  const [step, setStep] = useState<'channel' | 'more' | 'getting'>('channel')
  const [channel, setChannel] = useState<UpdateChannel>('stable')
  const [error, setError] = useState<string>()

  const finish = () => {
    setError(undefined)
    commands.setUpdateChannel(channel).then(
      (now) => {
        queries.setQueryData(['settings'], now)
        // Stable is what was installed: nothing to wait for. Dev is fetched at once.
        if (channel === 'dev') setStep('getting')
        else onDone()
      },
      (e: Error) => setError(e.message),
    )
  }

  return (
    <div className="welcome">
      <div className="welcome-panel">
        <header className="welcome-brand">
          <img src={logo} alt="" draggable={false} />
          <span>
            NosVibe<b>BOT</b>
          </span>
        </header>

        {step === 'channel' && (
          <form
            className="welcome-step"
            onSubmit={(e) => {
              e.preventDefault()
              setStep('more')
            }}
          >
            <h1>Which version do you want to use?</h1>
            <ChannelChoice value={channel} onChange={setChannel} />
            <p className="welcome-note">You can change this later in Settings.</p>
            <footer className="welcome-actions">
              <button className="btn btn-go" autoFocus>
                Next
              </button>
            </footer>
          </form>
        )}

        {step === 'more' && (
          <form
            className="welcome-step"
            onSubmit={(e) => {
              e.preventDefault()
              finish()
            }}
          >
            <h1>Before you start</h1>
            <label className="welcome-option">
              <span>
                <b>Keep running in the notification area</b>
                Closing the window hides NosVibeBOT next to the clock, and the bots play on.
              </span>
              <TrayChoice on={settings.minimizeToTray} />
            </label>
            <div className="welcome-option">
              <span>
                <b>Join our Discord</b>
                News, help, and the people who make NosVibeBOT.
              </span>
              <button type="button" className="btn btn-line" onClick={() => void commands.openDiscord().catch(() => undefined)}>
                Open Discord
              </button>
            </div>
            {error && <p className="welcome-error">{error}</p>}
            <footer className="welcome-actions">
              <button type="button" className="btn btn-line" onClick={() => setStep('channel')}>
                Back
              </button>
              <button className="btn btn-go" autoFocus>
                Continue
              </button>
            </footer>
          </form>
        )}

        {step === 'getting' && <GettingDev onDone={onDone} />}
      </div>
    </div>
  )
}

/** The two channels, each with what it means. Also on the Settings page. */
export function ChannelChoice({
  value,
  onChange,
  disabled,
}: {
  value: UpdateChannel | undefined
  onChange: (channel: UpdateChannel) => void
  disabled?: boolean
}) {
  return (
    <div className="channel-choice" role="radiogroup" aria-label="Version">
      {CHANNELS.map((channel) => (
        <label key={channel.key} className="channel-card" data-checked={value === channel.key || undefined}>
          <input
            type="radio"
            name="update-channel"
            value={channel.key}
            checked={value === channel.key}
            disabled={disabled}
            onChange={() => onChange(channel.key)}
          />
          <b>{channel.label}</b>
          <span>{channel.text}</span>
        </label>
      ))}
    </div>
  )
}

/** The notification-area setting, kept as soon as it is changed; `on` is what NosVibeBOT has. */
function TrayChoice({ on }: { on: boolean }) {
  const queries = useQueryClient()
  const [asked, setAsked] = useState<boolean>()
  return (
    <Switch
      checked={asked ?? on}
      onChange={(e) => {
        const wanted = e.target.checked
        setAsked(wanted)
        // What NosVibeBOT kept is the settings of the whole app, the welcome's included.
        commands
          .setMinimizeToTray(wanted)
          .then(
            (now) => queries.setQueryData(['settings'], now),
            () => undefined,
          )
          .finally(() => setAsked(undefined))
      }}
      aria-label="Keep running in the notification area"
    />
  )
}

/**
 * The dev version, fetched at once after it was chosen: NosVibeBOT restarts in it when it is
 * downloaded. Whatever goes wrong (no dev release, no connection, a build that cannot update),
 * the app opens and the next check does the rest.
 */
function GettingDev({ onDone }: { onDone: () => void }) {
  const updates = useUpdates()
  const applying = useRef(false)
  // Something is being downloaded: that is waited for, however long it takes.
  const downloading = useRef(false)
  const state = updates?.state

  useEffect(() => {
    if (!updates || !state) return
    // Choosing the channel set the updater to checking: idle is after the check, which found nothing newer.
    if (!updates.installed || state.state === 'failed' || state.state === 'idle') return onDone()
    if (state.state === 'downloading') downloading.current = true
    if (state.state === 'ready' && !applying.current) {
      applying.current = true
      commands.applyUpdate().catch(() => onDone())
    }
  }, [updates, state, onDone])

  useEffect(() => {
    const timer = setTimeout(() => downloading.current || onDone(), GIVE_UP_MS)
    return () => clearTimeout(timer)
  }, [onDone])

  const percent = state?.state === 'downloading' ? state.percent : state?.state === 'ready' ? 100 : undefined
  return (
    <div className="welcome-step" aria-live="polite">
      <h1>Getting the dev version…</h1>
      <div className="welcome-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
        <i style={{ width: `${percent ?? 0}%` }} data-waiting={percent === undefined || undefined} />
      </div>
      <p className="welcome-note">
        {state?.state === 'downloading' && `Downloading ${state.version}: ${state.percent}%`}
        {state?.state === 'ready' && `Restarting into ${state.version}…`}
        {(!state || state.state === 'checking') && 'Looking for the newest dev release…'}
      </p>
      <footer className="welcome-actions">
        <button type="button" className="btn btn-line" onClick={onDone}>
          Continue without waiting
        </button>
      </footer>
    </div>
  )
}
