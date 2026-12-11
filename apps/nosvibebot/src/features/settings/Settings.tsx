import { useQuery, useQueryClient } from '@tanstack/react-query'
import { type ReactNode, useEffect, useRef, useState } from 'react'
import { commands } from '../../bridge/commands.ts'
import { Icon, type IconName, Select, Switch } from '@nosvibebot/ui'
import { mobbingLanguages, setMobbingLanguage, useMobbingLanguage } from '../../../../../plugins/mobbing/ui/text.ts'
import { useAbout } from '../../shared/about.ts'
import { useLibrary } from '../configs/library.ts'
import { forgetImages } from '../../shared/gameImage.ts'
import { hrefOf } from '../../shared/router.ts'
import type { SettingsView, UpdateChannel, UpdateState } from '../../protocol.ts'
import { DOWNGRADE_WARNING, useUpdates } from '../../shared/updates.ts'
import { ChannelChoice } from '../welcome/Welcome.tsx'
import { Layouts } from '../layouts/Layouts.tsx'
import type { Character } from '../party/party.ts'
import { NamesDialog } from './NamesDialog.tsx'

/** The tabs of the page, each with its route: `#settings/<key>`. */
const TABS = [
  { key: 'general', label: 'General', icon: 'sliders' },
  { key: 'privacy', label: 'Privacy', icon: 'users' },
  { key: 'layouts', label: 'Game layouts', icon: 'shield' },
  { key: 'data', label: 'Your data', icon: 'file' },
] as const satisfies readonly { key: string; label: string; icon: IconName }[]

/** The settings, as NosVibeBOT has them now; asked each time the page is opened. */
export function useSettings() {
  const queries = useQueryClient()
  const query = useQuery({ queryKey: ['settings'], queryFn: commands.settings, staleTime: 0 })
  const [failure, setFailure] = useState<string>()
  /** Changes a setting; the page shows what NosVibeBOT answers, or why it could not. */
  const change = (asked: Promise<SettingsView>) =>
    asked.then(
      (now) => {
        queries.setQueryData(['settings'], now)
        setFailure(undefined)
        return now
      },
      (e: Error) => {
        setFailure(e.message)
        throw e
      },
    )
  return { settings: query.data, error: failure ?? query.error?.message, change }
}

/**
 * What is set for NosVibeBOT, and where it keeps what it knows, in tabs. `path` is the route after `#settings`: the tab,
 * then (for the game layouts) the layout open.
 */
export function SettingsPage({ path, characters }: { path: string[]; characters: Character[] }) {
  const about = useAbout()
  const tab = TABS.find((t) => t.key === path[0]) ?? TABS[0]
  return (
    <div className="page settings-page" data-tab={tab.key}>
      <header className="settings-head">
        <h1 className="page-title">Settings</h1>
        <p className="hero-sub">Everything NosVibeBOT knows stays on this PC.</p>
      </header>
      <nav className="settings-tabs" role="tablist" aria-label="Settings">
        {TABS.map((t) => (
          <a key={t.key} role="tab" aria-selected={t.key === tab.key} href={hrefOf(['settings', t.key])}>
            <Icon name={t.icon} />
            {t.label}
          </a>
        ))}
      </nav>
      <div className="settings-panel" role="tabpanel">
        {tab.key === 'general' && (
          <>
            <Updates />
            <GameData />
            <MobbingLanguage />
            <Window />
          </>
        )}
        {tab.key === 'privacy' && <Privacy characters={characters} />}
        {tab.key === 'layouts' && <Layouts path={path.slice(1)} clients={characters.map((c) => c.client)} />}
        {tab.key === 'data' && <DataFolder />}
      </div>
      {about && <p className="settings-version">NosVibeBOT {about.version}</p>}
    </div>
  )
}

/** A group of settings: a heading, then one setting per row. */
function Section({ icon, title, summary, children }: { icon: IconName; title: string; summary: string; children: ReactNode }) {
  return (
    <section className="settings-section">
      <header>
        <span className="settings-icon">
          <Icon name={icon} />
        </span>
        <div>
          <h2>{title}</h2>
          <p>{summary}</p>
        </div>
      </header>
      <div className="settings-rows">{children}</div>
    </section>
  )
}

/** One setting: what it is on the left, how it is set on the right (or below, for a wide one). */
function Row({ title, children, control, wide }: { title: string; children: ReactNode; control: ReactNode; wide?: boolean }) {
  return (
    <div className="settings-row" data-wide={wide || undefined}>
      <div className="settings-text">
        <b>{title}</b>
        <p>{children}</p>
      </div>
      <div className="settings-control">{control}</div>
    </div>
  )
}

/** Which releases NosVibeBOT updates itself to, and where its updater is. */
function Updates() {
  const updates = useUpdates()
  const library = useLibrary()
  const { settings, error, change } = useSettings()
  const [confirming, setConfirming] = useState(false)
  const [failure, setFailure] = useState<string>()
  const switchTo = (channel: UpdateChannel) => void change(commands.setUpdateChannel(channel)).catch(ignore)
  const choose = (channel: UpdateChannel) => {
    if (channel === settings?.updateChannel) return
    // Back from dev can be back to an older version: the player is told first.
    if (channel === 'stable' && settings?.updateChannel === 'dev') setConfirming(true)
    else switchTo(channel)
  }
  const act = (asked: Promise<unknown>) => {
    setFailure(undefined)
    asked.catch((e: Error) => setFailure(e.message))
  }
  const state = updates?.state

  return (
    <Section icon="star" title="Updates" summary="NosVibeBOT updates itself, from the releases of the version you follow.">
      <Row title="Version" wide control={<ChannelChoice value={settings?.updateChannel} onChange={choose} disabled={!settings} />}>
        Which releases NosVibeBOT installs as updates.
      </Row>
      <Row
        title={updates ? `NosVibeBOT ${updates.version}` : 'NosVibeBOT'}
        control={
          state?.state === 'ready' ? (
            <button
              type="button"
              className="btn btn-go"
              onClick={() =>
                act(
                  library
                    .flush()
                    .catch(() => undefined)
                    .then(() => commands.applyUpdate()),
                )
              }
            >
              {state.downgrade ? 'Restart to switch' : 'Restart to update'}
            </button>
          ) : (
            <button
              type="button"
              className="btn btn-line"
              onClick={() => act(commands.checkForUpdates())}
              disabled={!updates?.installed || !updates.channel || state?.state === 'checking' || state?.state === 'downloading'}
            >
              Check for updates
            </button>
          )
        }
      >
        {updates === undefined
          ? 'Asking NosVibeBOT…'
          : updates.installed
            ? 'Updates are looked for when NosVibeBOT starts and every few hours, and downloaded in the background. A downloaded update is installed the next time NosVibeBOT starts.'
            : 'This copy of NosVibeBOT was not installed by its setup, so it does not update itself.'}
      </Row>
      {updates?.installed && state && <UpdateStatus state={state} />}
      {(failure ?? error) && <Status tone="bad">{failure ?? error}</Status>}
      {confirming && (
        <ConfirmDowngrade
          onConfirm={() => {
            setConfirming(false)
            switchTo('stable')
          }}
          onClose={() => setConfirming(false)}
        />
      )}
    </Section>
  )
}

function UpdateStatus({ state }: { state: UpdateState }) {
  switch (state.state) {
    case 'idle':
      return <Status tone="ok">Up to date</Status>
    case 'checking':
      return <Status>Looking for a newer version…</Status>
    case 'downloading':
      return (
        <Status>
          Downloading {state.version}: {state.percent}%
        </Status>
      )
    case 'ready':
      return (
        <Status tone="ok">
          {state.version} is downloaded.{' '}
          {state.downgrade ? 'Restart to switch to it.' : 'It is installed the next time NosVibeBOT starts, or now with a restart.'}
        </Status>
      )
    case 'failed':
      return <Status tone="bad">{state.reason}</Status>
  }
}

/** Asks before going from Dev back to Stable, which can be going back to an older version. */
function ConfirmDowngrade({ onConfirm, onClose }: { onConfirm: () => void; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
  }, [])
  return (
    <dialog
      ref={dialog}
      className="confirm-dialog"
      aria-labelledby="downgrade-title"
      onClose={onClose}
      onClick={(e) => e.target === e.currentTarget && onClose()}
    >
      <h2 id="downgrade-title">Switch to Stable?</h2>
      <p>{DOWNGRADE_WARNING}</p>
      <footer className="m-actions">
        <button type="button" className="btn btn-line" onClick={onClose} autoFocus>
          Stay on Dev
        </button>
        <button type="button" className="btn btn-go" onClick={onConfirm}>
          Switch to Stable
        </button>
      </footer>
    </dialog>
  )
}

/** The game's data folder. */
function GameData() {
  const queries = useQueryClient()
  const { settings, error, change } = useSettings()
  const [draft, setDraft] = useState<string>()
  const value = draft ?? settings?.gameData ?? ''
  const save = (path: string | undefined) => {
    setDraft(undefined)
    change(commands.setGameData(path)).then(() => {
      // The lists of what the game knows, and its images, are read from that folder.
      void queries.invalidateQueries({ queryKey: ['catalog'] })
      forgetImages()
    }, ignore)
  }
  const inUse = settings?.gameData && !settings.problem ? settings.gameData : settings?.detectedGameData

  return (
    <Section icon="monitor" title="Game" summary="Where NosVibeBOT reads the game's icons, maps and lists from.">
      <Row
        title="Game files"
        wide
        control={
          <>
            <form
              className="settings-path"
              onSubmit={(e) => {
                e.preventDefault()
                save(value.trim() || undefined)
              }}
            >
              <input
                className="field"
                placeholder="C:\Games\Nostale\NostaleData"
                value={value}
                onChange={(e) => setDraft(e.target.value)}
                aria-label="The game's data folder"
              />
              <button className="btn btn-go" disabled={draft === undefined}>
                Save
              </button>
              {settings?.gameData && (
                <button type="button" className="btn btn-line" onClick={() => save(undefined)}>
                  Forget
                </button>
              )}
            </form>
            {settings?.detectedGameData && settings.detectedGameData !== settings.gameData && (
              <button type="button" className="chip settings-suggestion" onClick={() => save(settings.detectedGameData)}>
                Use {settings.detectedGameData}, the folder of a game client running now
              </button>
            )}
            <GameDataState settings={settings} error={error} inUse={inUse} />
          </>
        }
      >
        The <code>NostaleData</code> folder of the game. Icons, maps and the lists of items, skills and monsters are read from it, also
        while no game client runs.
      </Row>
    </Section>
  )
}

function GameDataState({ settings, error, inUse }: { settings?: SettingsView; error?: string; inUse?: string }) {
  if (error) return <Status tone="bad">{error}</Status>
  if (settings === undefined) return <Status>Asking NosVibeBOT…</Status>
  if (settings.problem) return <Status tone="bad">{settings.problem}</Status>
  if (inUse) {
    return (
      <Status tone="ok">
        Reading {inUse}
        {!settings.gameData && ' (from the game client running now; save it to use it without one)'}
      </Status>
    )
  }
  return <Status tone="warn">No game files known: set the folder, or start a game client.</Status>
}

function Status({ tone, children }: { tone?: 'ok' | 'warn' | 'bad'; children: ReactNode }) {
  return (
    <p className="settings-status" data-tone={tone}>
      {children}
    </p>
  )
}

/** The names the characters are shown under. */
function Privacy({ characters }: { characters: Character[] }) {
  const queries = useQueryClient()
  const { settings, error, change } = useSettings()
  const [choosing, setChoosing] = useState(false)
  const on = settings?.anonymousNames ?? false
  // The dialog says itself why names cannot be kept; the page is told only what was kept.
  const choose = (names: Record<number, string>) =>
    commands.chooseNames(names).then((now) => {
      queries.setQueryData(['settings'], now)
      setChoosing(false)
    })
  const chosen = Object.keys(settings?.chosenNames ?? {}).length

  return (
    <Section icon="shield" title="Privacy" summary="What others see of the characters on a screenshot or a stream.">
      <Row
        title="Hide character names"
        control={
          <Switch
            checked={on}
            disabled={!settings}
            onChange={(e) => void change(commands.setAnonymousNames(e.target.checked)).catch(ignore)}
            aria-label="Hide character names"
          />
        }
      >
        Every character, your own included, gets a made-up name: on the map, in whispers, in the group and the friend list, in NosVibeBOT,
        and in its plugins and tools. Game clients share them, so a character has the same name in all of them. Characters already on the
        map are renamed at once, the rest of what the game shows with the next map.
      </Row>
      <Row
        title="Names of your characters"
        control={
          <div className="settings-buttons">
            <button type="button" className="btn btn-line" onClick={() => setChoosing(true)} disabled={!settings}>
              Choose names
            </button>
            <button
              type="button"
              className="btn btn-line"
              onClick={() => void change(commands.shuffleNames()).catch(ignore)}
              disabled={!on}
              title="Other made-up names for everyone whose name was not chosen"
            >
              New names
            </button>
          </div>
        }
      >
        {chosen > 0
          ? `${chosen} ${chosen === 1 ? 'character has a name' : 'characters have names'} of your choosing; the others get made-up ones.`
          : 'Give the characters of your game clients names of your choosing, instead of made-up ones.'}
      </Row>
      {error && <Status tone="bad">{error}</Status>}
      {choosing && settings && (
        <NamesDialog characters={characters} chosen={settings.chosenNames} onSave={choose} onClose={() => setChoosing(false)} />
      )}
    </Section>
  )
}

function MobbingLanguage() {
  const preference = useMobbingLanguage()
  const [error, setError] = useState(false)
  return (
    <Section icon="sliders" title="Mobbing" summary="Language for contribution, statistics and consumables.">
      <Row
        title="Language"
        control={
          <Select
            aria-label="Mobbing language"
            value={preference}
            onChange={(event) => {
              try {
                setMobbingLanguage(event.target.value)
                setError(false)
              } catch {
                setError(true)
              }
            }}
          >
            <option value="auto">Automatic</option>
            {Object.entries(mobbingLanguages).map(([code, name]) => (
              <option key={code} value={code} lang={code}>
                {name}
              </option>
            ))}
          </Select>
        }
      >
        Automatic uses your preferred system language when available.
      </Row>
      {error && <Status tone="bad">Could not save your language preference.</Status>}
    </Section>
  )
}

/** What the window does. */
function Window() {
  const { settings, error, change } = useSettings()
  return (
    <Section icon="panel" title="Window" summary="How NosVibeBOT's window behaves.">
      <Row
        title="Keep running in the notification area"
        control={
          <Switch
            checked={settings?.minimizeToTray ?? false}
            disabled={!settings}
            onChange={(e) => void change(commands.setMinimizeToTray(e.target.checked)).catch(ignore)}
            aria-label="Keep running in the notification area"
          />
        }
      >
        Closing the window hides NosVibeBOT next to the clock, and the bots play on; its icon there opens the window again or quits
        NosVibeBOT. Off, closing the window quits NosVibeBOT.
      </Row>
      {error && <Status tone="bad">{error}</Status>}
    </Section>
  )
}

/** Where NosVibeBOT keeps its files: for the player to look at, copy and pass on. */
function DataFolder() {
  const about = useAbout()
  const [error, setError] = useState<string>()
  const open = (folder: 'data' | 'layouts') => void commands.openFolder(folder).catch((e: Error) => setError(e.message))

  return (
    <Section icon="file" title="Your data" summary="Configs, macros and what each character plays, as files.">
      <Row
        title="Data folder"
        control={
          <button type="button" className="btn btn-line" onClick={() => open('data')}>
            Open folder
          </button>
        }
      >
        <code className="settings-path-text">{about?.dataFolder ?? '…'}</code>
        Configs and macros are <code>.yaml</code> files in <code>configs</code>, sets in <code>sets</code>, and what each character plays in{' '}
        <code>characters</code>. Copy the folder to back them up or to take them to another PC. Files changed by hand are read the next time
        NosVibeBOT starts.
      </Row>
      <Row
        title="Game layouts"
        control={
          <button type="button" className="btn btn-line" onClick={() => open('layouts')}>
            Open folder
          </button>
        }
      >
        What NosVibeBOT needs to know about each version of the game: one <code>.json</code> file per version in <code>layouts</code>. After
        an update of the game, a new file there (or under <a href={hrefOf(['settings', 'layouts'])}>Game layouts</a>) is all it takes; it is
        picked up without a restart.
      </Row>
      {error && <Status tone="bad">{error}</Status>}
    </Section>
  )
}

/** A failure is shown by useSettings; nothing else is to be done about it. */
function ignore() {}
