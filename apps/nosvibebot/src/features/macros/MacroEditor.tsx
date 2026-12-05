import { useEffect, useMemo, useRef, useState } from 'react'
import { useLibrary } from '../configs/library.ts'
import { characterKey, freshName, helpText, newCharacter } from './model.ts'
import { type Character, nameOf, sourceOf } from '../party/party.ts'
import type { MacroBotConfigs, MacroCharacter, MacroConfig, MacroRun, OwnedConfig, Trigger } from '../../protocol.ts'
import type { Source } from '../configs/ConfigContent.tsx'
import { ConfigPicker } from '../configs/ConfigPicker.tsx'
import { Icon } from '@nosvibebot/ui'
import { ChecksEditor } from './ChecksEditor.tsx'
import { EditorEnvContext, MapInput, NumberInput, Select, TextInput } from './inputs.tsx'
import { HelpSwitches, StepsEditor } from './StepsEditor.tsx'

const TRIGGER_OPTIONS: { type: Trigger['type']; label: string; desc: string }[] = [
  { type: 'manual', label: 'By hand', desc: 'When you press Run now, or when a route reaches a point that runs it.' },
  { type: 'interval', label: 'On a timer', desc: 'Again and again, every few minutes.' },
  { type: 'condition', label: 'When something holds', desc: 'When HP, monsters, players or the bags say so.' },
  { type: 'map_entered', label: 'On entering a map', desc: 'Each time the character arrives on a map.' },
  { type: 'packet', label: 'On a packet', desc: 'When the game sends or receives a packet. For advanced use.' },
]

interface Props {
  config: MacroConfig
  /** Without it the macro is only shown. */
  onChange?: (config: MacroConfig) => void
  /** Whose game files icons and maps come from when no character plays a column. */
  source: Source
  /** The characters in the game that can play the macro. */
  playable?: Character[]
  /** The character playing each column, by place; absent where none does. */
  cast?: (Character | undefined)[]
  /** Another character plays a column. */
  onCast?: (index: number, key: string | undefined) => void
  /** The run of this macro shown beside it: its steps are highlighted, its error marked. */
  run?: MacroRun
}

/** A macro laid out as a clear recipe: 1) When it starts, 2) Who plays & what steps they run. */
export function MacroEditor({ config, onChange, source, playable = [], cast = [], onCast, run }: Props) {
  const readOnly = !onChange
  const characters = config.characters
  const names = useMemo(() => characters.map((c) => c.name), [characters])
  const setCharacter = (index: number, next: MacroCharacter) =>
    onChange?.({ ...config, characters: characters.map((c, i) => (i === index ? next : c)) })

  const add = () => onChange?.({ ...config, characters: [...characters, newCharacter(freshName(characters))] })
  const duplicate = (index: number) => {
    const copy = structuredClone(characters[index]!)
    copy.name = freshName(characters)
    onChange?.({ ...config, characters: [...characters.slice(0, index + 1), copy, ...characters.slice(index + 1)] })
  }
  const remove = (index: number) => {
    if (window.confirm(`Remove ${characters[index]!.name} and its steps from the macro?`))
      onChange?.({ ...config, characters: characters.filter((_, i) => i !== index) })
  }
  const move = (index: number, by: number) => {
    const next = [...characters]
    const [moved] = next.splice(index, 1)
    next.splice(index + by, 0, moved!)
    onChange?.({ ...config, characters: next })
  }

  return (
    <div className="macro-editor" data-party={characters.length > 1 || undefined}>
      <TriggerCard trigger={config.trigger} readOnly={readOnly} onChange={(trigger) => onChange?.({ ...config, trigger })} />
      <div className="macro-columns" data-count={characters.length}>
        {characters.map((character, index) => (
          <CharacterColumn
            key={index}
            index={index}
            config={config}
            character={character}
            names={names}
            playedBy={cast[index]}
            playable={playable}
            source={source}
            run={run}
            readOnly={readOnly}
            onChange={(next) => setCharacter(index, next)}
            onCast={onCast && ((key) => onCast(index, key))}
            onAddCharacter={!readOnly && characters.length === 1 ? add : undefined}
            onDuplicate={() => duplicate(index)}
            onRemove={characters.length > 1 ? () => remove(index) : undefined}
            onMove={characters.length > 1 ? (by) => move(index, by) : undefined}
          />
        ))}
        {!readOnly && characters.length > 1 && (
          <button type="button" className="add-column" onClick={add} title="Add another character to play together">
            <Icon name="plus" />
            <b>Add a character</b>
            <small>Another party member with steps of its own</small>
          </button>
        )}
      </div>
    </div>
  )
}

/** Step 1 of the recipe: when the macro starts, chosen with clear visual pills. */
function TriggerCard({ trigger, readOnly, onChange }: { trigger: Trigger; readOnly: boolean; onChange: (trigger: Trigger) => void }) {
  const env = useMemo(() => ({ source: undefined, readOnly, characters: [], self: 0, live: [] }), [readOnly])
  const choose = (type: Trigger['type']) => {
    if (type === trigger.type || readOnly) return
    switch (type) {
      case 'manual':
        return onChange({ type })
      case 'interval':
        return onChange({ type, seconds: 300 })
      case 'condition':
        return onChange({ type, checks: [{ type: 'player_hp', cmp: 'below', value: 40 }], any: false, cooldownSeconds: 10 })
      case 'map_entered':
        return onChange({ type })
      case 'packet':
        return onChange({ type, direction: 'received', header: '' })
    }
  }
  const current = TRIGGER_OPTIONS.find((opt) => opt.type === trigger.type) ?? TRIGGER_OPTIONS[0]!

  return (
    <EditorEnvContext value={env}>
      <section className="setup-row trigger-row">
        <span className="setup-label">Starts</span>
        <div className="setup-body">
          <div className="trigger-pills" role="radiogroup" aria-label="When the macro starts">
            {TRIGGER_OPTIONS.map((opt) => (
              <button
                key={opt.type}
                type="button"
                role="radio"
                aria-checked={trigger.type === opt.type}
                disabled={readOnly}
                className="trigger-pill"
                data-advanced={opt.type === 'packet' || undefined}
                onClick={() => choose(opt.type)}
              >
                {opt.label}
              </button>
            ))}
          </div>
          <p className="setup-hint">
            {current.desc}
            {trigger.type !== 'manual' && ' It runs on its own once Auto-run is on.'}
          </p>

          {trigger.type !== 'manual' && (
            <div className="trigger-config">
              {trigger.type === 'interval' && (
                <span className="inline-fields">
                  <span className="muted">Every</span>
                  <NumberInput
                    label="Minutes"
                    value={Math.round((trigger.seconds / 60) * 100) / 100}
                    step={0.5}
                    max={1440}
                    onChange={(minutes) => onChange({ ...trigger, seconds: Math.max(1, Math.round(minutes * 60)) })}
                  />
                  <span className="muted">minutes</span>
                </span>
              )}
              {trigger.type === 'condition' && (
                <div className="trigger-cond-wrap">
                  <ChecksEditor
                    checks={trigger.checks}
                    any={trigger.any}
                    onChange={(checks, any) => onChange({ ...trigger, checks, any })}
                  />
                  <span className="inline-fields">
                    <span className="muted">Wait at least</span>
                    <NumberInput
                      label="Seconds before it may run again"
                      value={trigger.cooldownSeconds}
                      max={86_400}
                      onChange={(cooldownSeconds) => onChange({ ...trigger, cooldownSeconds })}
                    />
                    <span className="muted">seconds before running again</span>
                  </span>
                </div>
              )}
              {trigger.type === 'map_entered' && (
                <span className="inline-fields">
                  <span className="muted">Trigger on</span>
                  <Select
                    label="Which map"
                    value={trigger.mapId === undefined ? 'any' : 'one'}
                    options={[
                      ['any', 'any map change'],
                      ['one', 'this specific map:'],
                    ]}
                    onChange={(which) => onChange(which === 'any' ? { type: 'map_entered' } : { type: 'map_entered', mapId: 1 })}
                  />
                  {trigger.mapId !== undefined && (
                    <MapInput mapId={trigger.mapId} mapName={trigger.mapName} onChange={(map) => onChange({ ...trigger, ...map })} />
                  )}
                </span>
              )}
              {trigger.type === 'packet' && (
                <span className="inline-fields">
                  <span className="muted">Header</span>
                  <TextInput
                    label="Header"
                    placeholder="dlg"
                    value={trigger.header}
                    onChange={(header) => onChange({ ...trigger, header: header.trim() })}
                  />
                  <Select
                    label="Which way"
                    value={trigger.direction}
                    options={[
                      ['received', 'from server'],
                      ['sent', 'to server'],
                    ]}
                    onChange={(direction) => onChange({ ...trigger, direction })}
                  />
                  <TextInput
                    label="Containing (optional)"
                    placeholder="Optional text filter"
                    value={trigger.contains ?? ''}
                    onChange={(contains) => onChange({ ...trigger, contains: contains || undefined })}
                  />
                </span>
              )}
            </div>
          )}
        </div>
      </section>
    </EditorEnvContext>
  )
}

interface ColumnProps {
  index: number
  config: MacroConfig
  character: MacroCharacter
  names: string[]
  playedBy?: Character
  playable: Character[]
  source: Source
  run?: MacroRun
  readOnly: boolean
  onChange: (character: MacroCharacter) => void
  onCast?: (key: string | undefined) => void
  onAddCharacter?: () => void
  onDuplicate: () => void
  onRemove?: () => void
  onMove?: (by: number) => void
}

/** One character's recipe: who plays it, collapsible bot behavior, and its steps. */
function CharacterColumn(props: ColumnProps) {
  const { index, character, names, playedBy, playable, source, run, readOnly, onChange } = props
  const several = names.length > 1
  const running = run?.state === 'running'
  const activeStep = running ? run.steps?.[index] || undefined : undefined
  const env = useMemo(
    () => ({
      source: playedBy ? sourceOf(playedBy) : source,
      character: playedBy,
      readOnly,
      activeStep,
      characters: names,
      self: index,
      live: playable,
    }),
    [playedBy, source, readOnly, activeStep, names, index, playable],
  )
  const keyTaken = names.some((name, i) => i !== index && characterKey(name) === characterKey(character.name))

  return (
    <EditorEnvContext value={env}>
      <section className="macro-column" data-running={running || undefined} data-single={!several || undefined}>
        {several ? (
          <header className="column-head">
            <span className="avatar" aria-hidden>
              {character.name.trim().charAt(0).toUpperCase() || '?'}
            </span>
            <span className="column-title">
              {readOnly ? (
                <b>{character.name}</b>
              ) : (
                <input
                  className="column-name"
                  aria-label="Role name of this character"
                  value={character.name}
                  maxLength={24}
                  onChange={(e) => onChange({ ...character, name: e.target.value })}
                />
              )}
            </span>
            {!readOnly && (
              <ColumnMenu
                index={index}
                count={names.length}
                onDuplicate={props.onDuplicate}
                onRemove={props.onRemove}
                onMove={props.onMove}
              />
            )}
            {props.onCast && <PlayedBy playedBy={playedBy} playable={playable} onCast={props.onCast} />}
          </header>
        ) : (
          (props.onCast || props.onAddCharacter) && (
            <div className="setup-row">
              <span className="setup-label">Played by</span>
              <div className="setup-body setup-inline">
                {props.onCast && <PlayedBy playedBy={playedBy} playable={playable} onCast={props.onCast} />}
                {props.onAddCharacter && (
                  <button
                    type="button"
                    className="link-btn"
                    onClick={props.onAddCharacter}
                    title="Add a second character so they work together"
                  >
                    <Icon name="users" />
                    Add a party member
                  </button>
                )}
              </div>
            </div>
          )
        )}

        {keyTaken && (
          <p className="notice-line" data-tone="bad">
            Two characters cannot share the same role name.
          </p>
        )}

        <div className="setup-row">
          <span className="setup-label">While it runs</span>
          <div className="setup-body">
            <BotSection character={character} readOnly={readOnly} onChange={onChange} source={env.source} />
          </div>
        </div>
        <ProgramSection character={character} onChange={readOnly ? undefined : onChange} />
      </section>
    </EditorEnvContext>
  )
}

/** Which of the characters in the game plays a column. */
function PlayedBy({
  playedBy,
  playable,
  onCast,
}: {
  playedBy?: Character
  playable: Character[]
  onCast: (key: string | undefined) => void
}) {
  return (
    <select
      className="field played-by"
      aria-label="Played by"
      value={playedBy?.client.id ?? ''}
      onChange={(e) => onCast(e.target.value || undefined)}
    >
      <option value="">{playable.length === 0 ? 'No character in game' : 'Nobody yet'}</option>
      {playable.map((c) => (
        <option key={c.client.id} value={c.client.id}>
          {nameOf(c)}
        </option>
      ))}
    </select>
  )
}

function ColumnMenu({
  index,
  count,
  onDuplicate,
  onRemove,
  onMove,
}: {
  index: number
  count: number
  onDuplicate: () => void
  onRemove?: () => void
  onMove?: (by: number) => void
}) {
  const [open, setOpen] = useState(false)
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!open) return
    const away = (event: PointerEvent) => !box.current?.contains(event.target as Node) && setOpen(false)
    document.addEventListener('pointerdown', away)
    return () => document.removeEventListener('pointerdown', away)
  }, [open])
  const act = (action: () => void) => () => {
    setOpen(false)
    action()
  }
  return (
    <div className="menu" ref={box}>
      <button type="button" className="icon-btn" aria-label="More for this character" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Icon name="more" />
      </button>
      {open && (
        <div className="menu-list" role="menu">
          <button type="button" role="menuitem" onClick={act(onDuplicate)}>
            <Icon name="copy" />
            Duplicate
          </button>
          {onMove && index > 0 && (
            <button type="button" role="menuitem" onClick={act(() => onMove(-1))}>
              Move left
            </button>
          )}
          {onMove && index < count - 1 && (
            <button type="button" role="menuitem" onClick={act(() => onMove(1))}>
              Move right
            </button>
          )}
          {onRemove && (
            <button type="button" role="menuitem" className="danger" onClick={act(onRemove)}>
              <Icon name="x" />
              Remove
            </button>
          )}
        </div>
      )}
    </div>
  )
}

const CONFIG_KINDS = [
  ['combat', 'Combat'],
  ['skills', 'Skills'],
  ['items', 'Items'],
  ['drops', 'Drop'],
] as const

/** Compact 1-line summary of bot behavior while the macro runs; expands on click so beginners stay focused. */
function BotSection({
  character,
  readOnly,
  onChange,
  source,
}: {
  character: MacroCharacter
  readOnly: boolean
  onChange: (c: MacroCharacter) => void
  source: Source
}) {
  const library = useLibrary()
  const [expanded, setExpanded] = useState(false)
  const [showConfigs, setShowConfigs] = useState(false)
  const help = character.bot
  const configs = character.configs ?? {}
  const chosen = CONFIG_KINDS.filter(([kind]) => configs[kind]).length
  const setConfig = (kind: keyof MacroBotConfigs, id: string | undefined) => {
    const next = { ...configs, [kind]: id }
    onChange({ ...character, configs: Object.values(next).some(Boolean) ? next : undefined })
  }

  const summary = help.route
    ? 'The bot keeps playing its route alongside.'
    : `The macro moves the character; the bot helps with ${helpText(help)}${chosen > 0 ? `, using ${chosen} config${chosen > 1 ? 's' : ''} of its own` : ''}.`

  return (
    <div className="bot-summary-box" data-open={expanded || undefined}>
      <button type="button" className="bot-summary-bar" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
        <span className="bot-summary-text">{summary}</span>
        <span className="bot-summary-action">
          {expanded ? 'Done' : 'Change'}
          <Icon name="chevron" />
        </span>
      </button>

      {expanded && (
        <div className="bot-section">
          <div className="bot-mode" role="radiogroup" aria-label="The bot while the macro runs">
            <button
              type="button"
              role="radio"
              aria-checked={!help.route}
              disabled={readOnly}
              onClick={() => onChange({ ...character, bot: { ...help, route: false } })}
            >
              <b>The macro takes over</b>
              <small>The route pauses; the bot only helps with what is switched on below</small>
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={help.route}
              disabled={readOnly}
              onClick={() => onChange({ ...character, bot: { ...help, route: true } })}
            >
              <b>Alongside the bot</b>
              <small>The bot keeps walking its route as usual</small>
            </button>
          </div>
          {!help.route && (
            <>
              <div className="bot-help-row">
                <span className="muted small">The bot keeps doing</span>
                <HelpSwitches help={help} onChange={(bot) => onChange({ ...character, bot })} />
              </div>
              <button type="button" className="configs-toggle" aria-expanded={showConfigs} onClick={() => setShowConfigs(!showConfigs)}>
                <Icon name="file" />
                {chosen === 0
                  ? 'With the character’s own configs. Choose others'
                  : `With ${chosen} config${chosen > 1 ? 's' : ''} chosen here`}
                <Icon name="chevron" />
              </button>
              {showConfigs && (
                <div className="config-cards">
                  {CONFIG_KINDS.map(([kind, label]) => {
                    const list = (library.configs ?? [])
                      .filter((config): config is OwnedConfig => config.kind === kind)
                      .sort((a, b) => a.name.localeCompare(b.name))
                    return (
                      <div key={kind} className="config-card">
                        <span className="config-card-label">{label}</span>
                        {readOnly ? (
                          <b>{list.find((c) => c.id === configs[kind])?.name ?? 'Character’s own'}</b>
                        ) : (
                          <ConfigPicker
                            configs={list}
                            chosen={list.find((c) => c.id === configs[kind])}
                            source={source}
                            onChoose={(id) => setConfig(kind, id)}
                            noneTitle="Character’s own"
                            none="Use whatever config the character already has"
                            label={`${label} config override`}
                          />
                        )}
                      </div>
                    )
                  })}
                </div>
              )}
            </>
          )}
        </div>
      )}
    </div>
  )
}

interface ProgramProps {
  character: MacroCharacter
  onChange?: (character: MacroCharacter) => void
}

/** What a character does: its steps, put together from cards. */
function ProgramSection({ character, onChange }: ProgramProps) {
  const program = character.program
  return (
    <div className="column-program" data-kind={program.type}>
      <h3 className="program-head">Steps</h3>
      <StepsEditor steps={program.steps} onChange={(steps) => onChange?.({ ...character, program: { type: 'steps', steps } })} />
    </div>
  )
}
