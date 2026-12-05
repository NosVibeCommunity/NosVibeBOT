import type { CSSProperties, KeyboardEvent, MouseEvent } from 'react'
import { type Character, classLabel, gaugeText, integrityNotice, layoutNotice, mapLabel, nameOf, stateOf, tintOf } from './party.ts'
import type { Gauge } from '../../protocol.ts'
import { Icon } from '@nosvibebot/ui'
import { Portrait } from './Portrait.tsx'

interface CardProps {
  character: Character
  /** Whether to say which PC it runs on: only worth it with more than one. */
  onOpen: () => void
  onInject: () => void
  onToggleBot: () => void
}

const tint = (c: Character) => ({ '--tint': tintOf(c) }) as CSSProperties

/** Makes a non-button element behave like one for keyboard users. */
const onActivate = (action: () => void) => (e: KeyboardEvent) => {
  if (e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ')) {
    e.preventDefault()
    action()
  }
}

/** Where the character stands: a dot and a word, coloured by how things go. */
export function State({ character }: { character: Character }) {
  const state = stateOf(character)
  return (
    <span className="state" data-tone={state.tone} data-running={(character.client.botRunning && state.tone === 'ok') || undefined}>
      <i aria-hidden="true" />
      {state.label}
    </span>
  )
}

/** Level, and hero level when there is one, as the game shows it. */
export function LevelPlate({ character }: { character: Character }) {
  const player = character.client.game?.player
  if (!player) return null
  return (
    <span className="lvl" title={player.heroLevel ? `Level ${player.level}, hero level ${player.heroLevel}` : `Level ${player.level}`}>
      <b>{player.level}</b>
      {player.heroLevel ? <em>+{player.heroLevel}</em> : null}
    </span>
  )
}

/** A thick game-style gauge, its amount written inside. */
export function GaugeBar({ kind, gauge }: { kind: 'hp' | 'mp'; gauge?: Gauge }) {
  const text = gauge && gaugeText(gauge)
  return (
    <div className="bar" data-kind={kind} data-empty={!gauge || undefined}>
      <i style={{ width: `${gauge?.percent ?? 0}%` }} />
      <span className="bar-tag">{kind.toUpperCase()}</span>
      <span className="bar-val">
        {text ? (
          <>
            {text.current}
            {text.max && <small> / {text.max}</small>}
          </>
        ) : (
          '–'
        )}
      </span>
    </div>
  )
}

/** One line under the name: what the character is and where, or where the client runs. */
function Whereabouts({ character }: { character: Character }) {
  const game = character.client.game
  if (!game) return <p className="frame-meta">Process {character.client.pid}</p>
  return (
    <p className="frame-meta">
      {classLabel(game.player.class)} <span>in</span> {mapLabel(character)}
    </p>
  )
}

/** Quick action: injects when ready, or starts and stops the character's bot once in game. */
export function Action({ character, onInject, onToggleBot }: { character: Character; onInject: () => void; onToggleBot: () => void }) {
  const { status, game, botRunning } = character.client
  const name = nameOf(character)
  const stop = (fn: () => void) => (e: MouseEvent) => {
    e.stopPropagation()
    fn()
  }

  if (status === 'connected') {
    if (!game) {
      return (
        <button className="act" disabled title="Waiting for a character in game" aria-label={`Waiting for ${name}`}>
          <Icon name="play" />
          Start
        </button>
      )
    }
    return botRunning ? (
      <button className="act stop" onClick={stop(onToggleBot)} title="Stop the bot" aria-label={`Stop ${name}'s bot`}>
        <Icon name="stop" />
        Stop
      </button>
    ) : (
      <button className="act start" onClick={stop(onToggleBot)} title="Start the bot" aria-label={`Start ${name}'s bot`}>
        <Icon name="play" />
        Start
      </button>
    )
  }

  // Not the official game client: injected only at the player's own risk, which they are asked first.
  const risk = integrityNotice(character)
  return (
    <button
      className="act start"
      disabled={status === 'injecting'}
      onClick={stop(onInject)}
      title={status === 'injecting' ? 'Injecting…' : (risk?.hint ?? 'Inject NosVibeBOT into this client')}
      aria-label={`Inject NosVibeBOT into ${name}`}
    >
      <Icon name="play" />
      {status === 'injecting' ? 'Injecting…' : 'Inject'}
    </button>
  )
}

/** What the player should know first: an error, a client that is not the official one, an unsupported game version, or nothing. */
function Notice({ character }: { character: Character }) {
  const notice = layoutNotice(character)
  const risk = integrityNotice(character)
  if (character.error) {
    return (
      <p className="frame-notice" data-tone="bad" title={character.error}>
        {character.error}
      </p>
    )
  }
  if (risk) {
    return (
      <p className="frame-notice" data-tone={risk.tone} title={risk.hint}>
        {risk.text}
      </p>
    )
  }
  if (!notice) return null
  return (
    <p className="frame-notice" data-tone={notice.tone} title={notice.text}>
      {notice.text}
    </p>
  )
}

/** A party frame: the main view of a character on the Party page. */
export function CharacterFrame({ character, onOpen, onInject, onToggleBot }: CardProps) {
  const player = character.client.game?.player
  const connected = character.client.status === 'connected'
  const running = connected && character.client.botRunning === true

  return (
    <article
      className="frame"
      data-off={!connected || undefined}
      data-running={running || undefined}
      style={tint(character)}
      tabIndex={0}
      onClick={onOpen}
      onKeyDown={onActivate(onOpen)}
      aria-label={`${nameOf(character)}, ${stateOf(character).label}. Open details`}
    >
      <div className="frame-portrait">
        <Portrait character={character} />
        <LevelPlate character={character} />
      </div>

      <div className="frame-id">
        <div className="frame-head">
          <h3 className="frame-name">{nameOf(character)}</h3>
          <State character={character} />
        </div>
        <Whereabouts character={character} />
      </div>

      {player ? (
        <div className="frame-bars">
          <GaugeBar kind="hp" gauge={player.hp} />
          <GaugeBar kind="mp" gauge={player.mp} />
        </div>
      ) : character.error ? null : (
        <p className="frame-hint">
          {connected ? 'Waiting for a character to enter the game.' : 'Inject NosVibeBOT to see this character and run its bot.'}
        </p>
      )}

      <Notice character={character} />

      <footer className="frame-foot">
        {!player && (
          <span className="frame-fact" title="Process">
            <Icon name="monitor" />
            {character.client.pid}
          </span>
        )}
        {player?.gold !== undefined && (
          <span className="frame-fact gold" title="Gold">
            <Icon name="coin" />
            {player.gold.toLocaleString('en-US')}
          </span>
        )}
        <Action character={character} onInject={onInject} onToggleBot={onToggleBot} />
      </footer>
    </article>
  )
}

/** One line of the compact list. */
export function CharacterRow({ character, onOpen, onInject, onToggleBot }: CardProps) {
  const player = character.client.game?.player
  const notice = integrityNotice(character) ?? layoutNotice(character)
  const hint = integrityNotice(character)?.hint
  return (
    <div
      className="row"
      role="listitem"
      data-off={character.client.status !== 'connected' || undefined}
      style={tint(character)}
      tabIndex={0}
      onClick={onOpen}
      onKeyDown={onActivate(onOpen)}
    >
      <div className="row-face">
        <Portrait character={character} />
      </div>
      <div className="row-id">
        <b>
          {nameOf(character)}
          <LevelPlate character={character} />
        </b>
        <State character={character} />
      </div>
      <div className="row-bars">
        <GaugeBar kind="hp" gauge={player?.hp} />
        <GaugeBar kind="mp" gauge={player?.mp} />
      </div>
      <div className="row-where" data-tone={character.error ? 'bad' : notice?.tone} title={character.error ?? hint}>
        <span>{character.error ?? notice?.text ?? (character.client.game ? mapLabel(character) : `Process ${character.client.pid}`)}</span>
      </div>
      <Action character={character} onInject={onInject} onToggleBot={onToggleBot} />
    </div>
  )
}
