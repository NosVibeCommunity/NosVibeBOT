import { useEffect, useRef, useState } from 'react'
import { STEP_GROUPS, STEP_KINDS, type StepGroup, innerLists, sizeOf, stepKindOf } from './model.ts'
import type { BotAction, BotHelp, CastTarget, PacketDirection, Step, StepType } from '../../protocol.ts'
import { Icon } from '@nosvibebot/ui'
import { SortableList } from '../../shared/SortableList.tsx'
import { ChecksEditor } from './ChecksEditor.tsx'
import { CellInput, MapInput, MonsterList, NumberInput, Select, TextInput, useEnv } from './inputs.tsx'
import { PathEditor } from './PathEditor.tsx'
import { RefPicker } from './pickers.tsx'

/** Friendlier category names for the visual step picker. */
const GROUP_LABEL: Record<StepGroup, string> = {
  Move: 'Movement',
  Fight: 'Combat & Skills',
  Items: 'Items & Actions',
  'Time-space': 'Time-spaces & Dialogs',
  Wait: 'Waiting',
  Decide: 'Conditions & Loops',
  Together: 'Party Sync',
  Bot: 'Bot Control',
  Tell: 'Notifications',
  Advanced: 'Advanced',
}

/** Most common steps shown first when opening the picker so beginners find them in one click. */
const POPULAR_STEPS: StepType[] = ['repeat', 'walk_path', 'map_steps', 'fight', 'cast_skill', 'use_item', 'wait', 'wait_until', 'if']

interface Props {
  steps: Step[]
  onChange: (steps: Step[]) => void
  /** The number of the first of these steps, as runs count them. */
  first?: number
  /** Inside another step: the list is drawn smaller and its empty text is shorter. */
  nested?: boolean
}

/** A visual flow of steps done one after another, with drag-to-reorder and a visual step picker. */
export function StepsEditor({ steps, onChange, first = 1, nested }: Props) {
  const { readOnly } = useEnv()
  const root = useRef<HTMLDivElement>(null)
  // Where a step was moved by its buttons, so focus can follow it once the list is drawn again.
  const moved = useRef<{ to: number; up: boolean }>(undefined)
  useEffect(() => {
    const target = moved.current
    if (!target) return
    moved.current = undefined
    const row = root.current?.querySelectorAll(':scope > .sortable > li')[target.to]
    const head = row?.querySelector(':scope > .step > .step-head')
    const buttons = [...(head?.querySelectorAll<HTMLButtonElement>(':scope > .step-card-actions > .step-move') ?? [])]
    const [up, down] = buttons
    // The same direction again, unless the step reached the end; then the way back.
    const next = target.up ? (up?.disabled ? down : up) : down?.disabled ? up : down
    next?.focus()
  }, [steps])
  const numbers: number[] = []
  let next = first
  for (const step of steps) {
    numbers.push(next)
    next += sizeOf(step)
  }
  const replace = (index: number, step: Step) => onChange(steps.map((old, i) => (i === index ? step : old)))
  const remove = (index: number) => onChange(steps.filter((_, i) => i !== index))
  const duplicate = (index: number) => {
    const copy = structuredClone(steps[index]!)
    onChange([...steps.slice(0, index + 1), copy, ...steps.slice(index + 1)])
  }
  const add = (type: StepType) => onChange([...steps, stepKindOf(type).create()])
  const move = (index: number, by: number) => {
    const to = index + by
    if (to < 0 || to >= steps.length) return
    const next = [...steps]
    next.splice(to, 0, ...next.splice(index, 1))
    moved.current = { to, up: by < 0 }
    onChange(next)
  }

  return (
    <div ref={root} className="steps" data-nested={nested || undefined}>
      {steps.length === 0 ? (
        <div className="steps-empty muted">
          {nested ? 'No steps in this branch yet.' : 'No steps yet — click “Add a step” below to build your sequence.'}
        </div>
      ) : readOnly ? (
        <ol className="sortable flow-list">
          {steps.map((step, index) => (
            <li key={index}>
              <StepCard
                step={step}
                number={numbers[index] ?? 0}
                onChange={(s) => replace(index, s)}
                onDuplicate={() => duplicate(index)}
                onRemove={() => remove(index)}
              />
            </li>
          ))}
        </ol>
      ) : (
        <SortableList
          items={steps.map((step, index) => ({ step, index }))}
          keyOf={({ index }) => index}
          onReorder={(items) => onChange(items.map(({ step }) => step))}
          aria-label="Steps, in the order they are done"
        >
          {({ step }, index) => (
            <StepCard
              step={step}
              number={numbers[index] ?? 0}
              onChange={(s) => replace(index, s)}
              onDuplicate={() => duplicate(index)}
              onRemove={() => remove(index)}
              onMoveUp={index > 0 ? () => move(index, -1) : undefined}
              onMoveDown={index < steps.length - 1 ? () => move(index, 1) : undefined}
            />
          )}
        </SortableList>
      )}
      {!readOnly && <StepPicker onAdd={add} nested={nested} />}
    </div>
  )
}

/** Visual, searchable step picker modal — zero page jumping, works anywhere including nested branches. */
function StepPicker({ onAdd, nested }: { onAdd: (type: StepType) => void; nested?: boolean }) {
  const { characters } = useEnv()
  const [open, setOpen] = useState(false)
  const [group, setGroup] = useState<'popular' | StepGroup>('popular')
  const [query, setQuery] = useState('')
  const dialog = useRef<HTMLDialogElement>(null)
  const searchRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    const el = dialog.current
    if (!open || !el) return
    if (!el.open) el.showModal()
    searchRef.current?.focus()
  }, [open])

  const close = () => {
    setOpen(false)
    setQuery('')
  }

  const groups = STEP_GROUPS.filter((g) => g !== 'Together' || characters.length > 1)
  const available = STEP_KINDS.filter((kind) => !kind.old && (kind.group !== 'Together' || characters.length > 1))
  const needle = query.trim().toLowerCase()
  const shown = needle
    ? available.filter(
        (k) =>
          k.label.toLowerCase().includes(needle) ||
          k.hint.toLowerCase().includes(needle) ||
          GROUP_LABEL[k.group].toLowerCase().includes(needle),
      )
    : group === 'popular'
      ? POPULAR_STEPS.flatMap((type) => {
          const found = available.find((k) => k.type === type)
          return found ? [found] : []
        })
      : available.filter((k) => k.group === group)

  const pick = (type: StepType) => {
    onAdd(type)
    close()
  }

  return (
    <div className="step-picker">
      <button type="button" className={`btn ${nested ? 'btn-line small' : 'btn-line'} step-add-btn`} onClick={() => setOpen(true)}>
        <Icon name="plus" />
        Add a step
      </button>
      {open && (
        <dialog
          ref={dialog}
          className="step-modal"
          aria-label="Choose a step to add"
          onClose={close}
          onCancel={(e) => {
            e.stopPropagation()
            close()
          }}
          onClick={(e) => e.target === e.currentTarget && close()}
        >
          <header className="step-modal-head">
            <div>
              <h3>Add a step</h3>
              <p className="muted small">Choose an action to add to your macro sequence.</p>
            </div>
            <button type="button" className="icon-btn" onClick={close} aria-label="Close">
              <Icon name="x" />
            </button>
          </header>
          <div className="step-picker-head">
            <label className="search grow-search">
              <Icon name="search" />
              <input
                ref={searchRef}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search actions (e.g. heal, walk, wait, buff, mount…)"
              />
              {query && (
                <button type="button" className="search-clear" onClick={() => setQuery('')} aria-label="Clear">
                  <Icon name="x" />
                </button>
              )}
            </label>
          </div>
          {!needle && (
            <div className="step-picker-cats" role="tablist" aria-label="Step categories">
              <button type="button" role="tab" aria-selected={group === 'popular'} onClick={() => setGroup('popular')}>
                Popular
              </button>
              {groups.map((g) => (
                <button key={g} type="button" role="tab" aria-selected={group === g} data-group={g} onClick={() => setGroup(g)}>
                  {GROUP_LABEL[g]}
                </button>
              ))}
            </div>
          )}
          <div className="step-picker-grid">
            {shown.length === 0 ? (
              <p className="muted small step-picker-empty">No actions match “{query}”.</p>
            ) : (
              shown.map((kind) => (
                <button key={kind.type} type="button" className="step-choice" data-group={kind.group} onClick={() => pick(kind.type)}>
                  <span className="step-choice-dot" />
                  <span className="step-choice-text">
                    <b>{kind.label}</b>
                    <small>{kind.hint}</small>
                  </span>
                </button>
              ))
            )}
          </div>
        </dialog>
      )}
    </div>
  )
}

interface CardProps {
  step: Step
  number: number
  onChange: (step: Step) => void
  onDuplicate: () => void
  onRemove: () => void
  /** Missing for the first step (up) and the last (down). */
  onMoveUp?: () => void
  onMoveDown?: () => void
}

/** One step: what it is, what it is about, and the steps inside it. */
function StepCard({ step, number, onChange, onDuplicate, onRemove, onMoveUp, onMoveDown }: CardProps) {
  const { readOnly, activeStep } = useEnv()
  const [showElse, setShowElse] = useState(() => step.type === 'if' && (step.else?.length ?? 0) > 0)
  const kind = stepKindOf(step.type)
  const lists = innerLists(step)
  let inner = number + 1

  const visibleLists = lists.filter((list) => !(step.type === 'if' && list.key === 'else' && !showElse && list.steps.length === 0))

  return (
    <div className="step" data-group={kind.group} data-active={activeStep === number || undefined}>
      <div className="step-head">
        <i className="step-no">{number}</i>
        <b className="step-label" title={kind.hint}>
          {kind.label}
        </b>
        <span className="step-fields">
          <StepFields step={step} onChange={onChange} />
        </span>
        {!readOnly && (
          <span className="step-card-actions">
            {(onMoveUp || onMoveDown) && (
              <>
                <button
                  type="button"
                  className="icon-btn step-move up"
                  title="Move up"
                  aria-label={`Move step ${number} up`}
                  disabled={!onMoveUp}
                  onClick={onMoveUp}
                >
                  <Icon name="chevron" />
                </button>
                <button
                  type="button"
                  className="icon-btn step-move"
                  title="Move down"
                  aria-label={`Move step ${number} down`}
                  disabled={!onMoveDown}
                  onClick={onMoveDown}
                >
                  <Icon name="chevron" />
                </button>
              </>
            )}
            <button type="button" className="icon-btn" title="Duplicate step" aria-label={`Duplicate step ${number}`} onClick={onDuplicate}>
              <Icon name="copy" />
            </button>
            <button type="button" className="icon-btn" title="Remove step" aria-label={`Remove step ${number}`} onClick={onRemove}>
              <Icon name="x" />
            </button>
          </span>
        )}
      </div>
      {step.type === 'walk_path' && (
        <div className="step-wide">
          <PathEditor mapId={step.mapId} mapName={step.mapName} points={step.points} onChange={(path) => onChange({ ...step, ...path })} />
        </div>
      )}
      {visibleLists.map((list) => {
        const start = inner
        inner += list.steps.reduce((sum, s) => sum + sizeOf(s), 0)
        return (
          <div key={list.key} className="step-inner">
            <span className="step-inner-label">{list.label}</span>
            <StepsEditor nested first={start} steps={list.steps} onChange={(steps) => onChange({ ...step, [list.key]: steps } as Step)} />
          </div>
        )
      })}
      {!readOnly && step.type === 'if' && !showElse && (step.else?.length ?? 0) === 0 && (
        <div className="step-inner-else">
          <button type="button" className="link-btn" onClick={() => setShowElse(true)}>
            <Icon name="plus" />
            Add “Otherwise” branch
          </button>
        </div>
      )}
    </div>
  )
}

const DIRECTIONS: [PacketDirection, string][] = [
  ['received', 'from the server'],
  ['sent', 'to the server'],
]

/** The inputs of a step, next to what it is. */
function StepFields({ step, onChange }: { step: Step; onChange: (step: Step) => void }) {
  const timeout = (seconds: number, set: (seconds: number) => void) => (
    <>
      <span className="muted">for up to</span>
      <NumberInput label="Timeout in seconds; 0 waits forever" value={seconds} max={86_400} onChange={set} />
      <span className="muted">{seconds === 0 ? 's (no limit)' : 's'}</span>
    </>
  )

  switch (step.type) {
    case 'walk_to':
    case 'use_portal':
      return <CellInput x={step.x} y={step.y} onChange={(cell) => onChange({ ...step, ...cell })} />
    case 'wait_for_map':
      return (
        <>
          <MapInput mapId={step.mapId} mapName={step.mapName} onChange={(map) => onChange({ ...step, ...map })} />
          {timeout(step.timeoutSeconds, (timeoutSeconds) => onChange({ ...step, timeoutSeconds }))}
        </>
      )
    case 'wait': {
      const random = step.maxMs !== undefined && step.maxMs > step.ms
      return (
        <>
          <NumberInput
            label="Seconds"
            value={step.ms / 1000}
            step={0.1}
            max={86_400}
            onChange={(s) => onChange({ ...step, ms: Math.round(s * 1000) })}
          />
          <span className="muted">to</span>
          <NumberInput
            label="Up to this many seconds, for a random wait; the same or less waits exactly the first"
            value={(step.maxMs ?? step.ms) / 1000}
            step={0.1}
            max={86_400}
            onChange={(s) => onChange({ ...step, maxMs: Math.round(s * 1000) > step.ms ? Math.round(s * 1000) : undefined })}
          />
          <span className="muted">{random ? 'seconds (random)' : 'seconds'}</span>
        </>
      )
    }
    case 'map_steps':
      return (
        <>
          <MapInput
            mapId={step.mapId ?? 0}
            mapName={step.mapName}
            onChange={(map) => onChange({ ...step, mapId: map.mapId || undefined, mapName: map.mapId ? map.mapName : undefined })}
          />
          {!step.mapId && <span className="muted small">(0: the map it is on)</span>}
          <span className="muted">· wait up to</span>
          <NumberInput
            label="Seconds to wait for the first monsters of the map"
            value={step.spawnSeconds}
            max={600}
            onChange={(spawnSeconds) => onChange({ ...step, spawnSeconds: Math.round(spawnSeconds) })}
          />
          <span className="muted">s for monsters</span>
        </>
      )
    case 'use_item':
      return <RefPicker kind="item" value={step.item} onChange={(item) => onChange({ ...step, item })} />
    case 'cast_skill':
      return (
        <>
          <RefPicker kind="skill" value={step.skill} onChange={(skill) => onChange({ ...step, skill })} />
          <CastOn step={step} onChange={onChange} />
        </>
      )
    case 'kill_monsters':
      return (
        <>
          <span className="muted">within</span>
          <NumberInput label="Radius in cells" value={step.radius} max={100} onChange={(radius) => onChange({ ...step, radius })} />
          <span className="muted">cells</span>
          <MonsterList monsters={step.monsters ?? []} onChange={(monsters) => onChange({ ...step, monsters })} />
          {timeout(step.timeoutSeconds, (timeoutSeconds) => onChange({ ...step, timeoutSeconds }))}
        </>
      )
    case 'walk_path':
      return null
    case 'go_to':
      return <OtherCharacter value={step.character} onChange={(character) => onChange({ ...step, character })} />
    case 'sync':
      return (
        <>
          <span className="muted">point</span>
          <TextInput
            label="Name of the meeting"
            placeholder="together"
            value={step.name}
            onChange={(name) => onChange({ ...step, name })}
          />
          <span className="muted small">characters pause here until all reach this point</span>
        </>
      )
    case 'bot_help':
      return <HelpSwitches help={step.help} onChange={(help) => onChange({ ...step, help })} />
    case 'fight':
      return (
        <>
          <span className="muted">within</span>
          <NumberInput
            label="Radius in cells; 0 uses your Combat config"
            value={step.radius}
            max={100}
            onChange={(radius) => onChange({ ...step, radius: Math.round(radius) })}
          />
          <span className="muted">{step.radius === 0 ? 'cells (Combat config)' : 'cells'}</span>
          <span className="muted">· clear for</span>
          <NumberInput
            label="Seconds nothing must be left for: monsters that come late or in waves are fought too"
            value={step.clearSeconds ?? 3}
            max={600}
            onChange={(clearSeconds) => onChange({ ...step, clearSeconds: Math.round(clearSeconds) })}
          />
          <span className="muted">s</span>
          {timeout(step.timeoutSeconds, (timeoutSeconds) => onChange({ ...step, timeoutSeconds }))}
        </>
      )
    case 'pick_up_items':
      return (
        <>
          <span className="muted">within</span>
          <NumberInput label="Radius in cells" value={step.radius} max={100} onChange={(radius) => onChange({ ...step, radius })} />
          <span className="muted">cells</span>
        </>
      )
    case 'talk_to_npc':
      return <RefPicker kind="npc" value={step.npc} onChange={(npc) => onChange({ ...step, npc })} />
    case 'rest':
      return (
        <Select
          label="Sit or stand"
          value={step.rest ? 'sit' : 'stand'}
          options={[
            ['sit', 'sit down'],
            ['stand', 'stand up'],
          ]}
          onChange={(value) => onChange({ ...step, rest: value === 'sit' })}
        />
      )
    case 'bot':
      return (
        <Select<BotAction>
          label="What the bot does"
          value={step.action === 'pause' ? 'standby' : step.action}
          options={[
            ['route', 'follows its route'],
            ['standby', 'only uses items'],
            ['start', 'starts'],
            ['stop', 'stops'],
            ['resume', 'returns to previous state'],
          ]}
          onChange={(action) => onChange({ ...step, action })}
        />
      )
    case 'send_packet':
      return (
        <>
          <Select
            label="Which way"
            value={step.direction}
            options={DIRECTIONS.map(([d]) => [d, d === 'sent' ? 'to the server' : 'to the game (simulated)'])}
            onChange={(direction) => onChange({ ...step, direction })}
          />
          <TextInput grow label="Packet" placeholder="say Hello" value={step.text} onChange={(text) => onChange({ ...step, text })} />
        </>
      )
    case 'wait_for_packet':
      return (
        <>
          <TextInput
            label="Header"
            placeholder="dlg"
            value={step.header}
            onChange={(header) => onChange({ ...step, header: header.trim() })}
          />
          <Select
            label="Which way"
            value={step.direction}
            options={DIRECTIONS}
            onChange={(direction) => onChange({ ...step, direction })}
          />
          <TextInput
            label="Containing (optional)"
            value={step.contains ?? ''}
            onChange={(contains) => onChange({ ...step, contains: contains || undefined })}
          />
          {timeout(step.timeoutSeconds, (timeoutSeconds) => onChange({ ...step, timeoutSeconds }))}
        </>
      )
    case 'log':
    case 'notify':
      return <TextInput grow label="Text" placeholder="Message…" value={step.text} onChange={(text) => onChange({ ...step, text })} />
    case 'if':
    case 'while':
      return <ChecksEditor checks={step.checks} any={step.any} onChange={(checks, any) => onChange({ ...step, checks, any })} />
    case 'wait_until':
      return (
        <>
          <ChecksEditor checks={step.checks} any={step.any} onChange={(checks, any) => onChange({ ...step, checks, any })} />
          {timeout(step.timeoutSeconds, (timeoutSeconds) => onChange({ ...step, timeoutSeconds }))}
        </>
      )
    case 'repeat':
      return (
        <>
          <NumberInput
            label="How many times; 0 is forever"
            value={step.times}
            max={1_000_000}
            onChange={(times) => onChange({ ...step, times: Math.round(times) })}
          />
          <span className="muted">{step.times === 0 ? 'times (forever)' : 'times'}</span>
        </>
      )
    case 'stop':
      return null
    case 'skip_dialogs':
      return (
        <>
          <Select
            label="Skip or show"
            value={step.skip ? 'skip' : 'show'}
            options={[
              ['skip', 'skip them'],
              ['show', 'show them again'],
            ]}
            onChange={(value) => onChange({ ...step, skip: value === 'skip' })}
          />
          {step.skip && <span className="muted small">until the macro ends; dialogs with a choice still show</span>}
        </>
      )
    case 'enter_time_space':
      return (
        <>
          <Select
            label="Where"
            value={step.stone ? 'stone' : 'here'}
            options={[
              ['here', 'standing on the stone'],
              ['stone', 'walk onto the stone at'],
            ]}
            onChange={(value) => onChange({ ...step, stone: value === 'stone' ? { x: 0, y: 0 } : undefined })}
          />
          {step.stone && <CellInput x={step.stone.x} y={step.stone.y} onChange={(stone) => onChange({ ...step, stone })} />}
          <Select
            label="Then"
            value={step.start ? 'start' : 'wait'}
            options={[
              ['start', 'and start it when it offers'],
              ['wait', 'without starting'],
            ]}
            onChange={(value) => onChange({ ...step, start: value === 'start' })}
          />
          <span className="muted">window within</span>
          <NumberInput
            label="How long its window may take, in seconds; 0 is 30"
            value={step.timeoutSeconds}
            max={600}
            onChange={(timeoutSeconds) => onChange({ ...step, timeoutSeconds: Math.round(timeoutSeconds) })}
          />
          <span className="muted">s</span>
        </>
      )
    case 'start_time_space':
      return (
        <>
          <span className="muted">whenever it offers to; wait here up to</span>
          <NumberInput
            label="Seconds to wait for it here; 0 goes on at once"
            value={step.timeoutSeconds}
            max={600}
            onChange={(timeoutSeconds) => onChange({ ...step, timeoutSeconds: Math.round(timeoutSeconds) })}
          />
          <span className="muted">{step.timeoutSeconds === 0 ? 's (go on at once)' : 's'}</span>
        </>
      )
    case 'pull_levers':
      return (
        <>
          <span className="muted">within</span>
          <NumberInput
            label="Radius in cells; 0 is the whole map"
            value={step.radius}
            max={255}
            onChange={(radius) => onChange({ ...step, radius: Math.round(radius) })}
          />
          <span className="muted">{step.radius === 0 ? 'cells (whole map)' : 'cells'}</span>
        </>
      )
    case 'finish_time_space':
      return (
        <Select
          label="Reward"
          value={step.leaveOnly ? 'leave' : 'reward'}
          options={[
            ['reward', 'take the reward, then leave'],
            ['leave', 'only leave'],
          ]}
          onChange={(value) => onChange({ ...step, leaveOnly: value === 'leave' || undefined })}
        />
      )
  }
}

/** Whom a skill is cast on: the character, the nearest enemy, or another character of the macro. */
function CastOn({ step, onChange }: { step: Step & { type: 'cast_skill' }; onChange: (step: Step) => void }) {
  const { characters, self } = useEnv()
  const others = characters.filter((_, index) => index !== self)
  const value = step.target === 'member' ? `member:${step.member ?? ''}` : step.target
  const options: [string, string][] = [
    ['character', 'on self'],
    ['nearest_enemy', 'on nearest enemy'],
    ...others.map((name): [string, string] => [`member:${name}`, `on ${name}`]),
  ]
  if (step.target === 'member' && !others.includes(step.member ?? '')) options.push([value, `on ${step.member || '?'} (missing)`])
  return (
    <Select
      label="On whom"
      value={value}
      options={options}
      onChange={(next) => {
        const [target, member] = next.startsWith('member:') ? ['member' as CastTarget, next.slice(7)] : [next as CastTarget, undefined]
        onChange({ ...step, target, member })
      }}
    />
  )
}

/** Another character of the macro. */
function OtherCharacter({ value, onChange }: { value: string; onChange: (name: string) => void }) {
  const { characters, self } = useEnv()
  const others = characters.filter((_, index) => index !== self)
  const options: [string, string][] = [['', 'Choose character…'], ...others.map((name): [string, string] => [name, name])]
  if (value && !others.includes(value)) options.push([value, `${value} (missing)`])
  return <Select label="Which character" value={value} options={options} onChange={onChange} />
}

/** What the bot does for the character: switched on and off. */
export function HelpSwitches({ help, onChange }: { help: BotHelp; onChange: (help: BotHelp) => void }) {
  const { readOnly } = useEnv()
  const switches: [keyof BotHelp, string, string][] = [
    ['items', 'Potions & Items', 'Potions, food, buffs from Items config'],
    ['fight', 'Auto-fight', 'Attack nearby monsters using Combat & Skills configs'],
    ['pickUp', 'Pick up loot', 'Pick up drops using Drop config'],
  ]
  return (
    <span className="help-switches" role="group" aria-label="What the bot helps with">
      {switches.map(([key, label, hint]) => (
        <button
          key={key}
          type="button"
          className="help-chip"
          aria-pressed={help[key]}
          title={hint}
          disabled={readOnly}
          onClick={() => onChange({ ...help, [key]: !help[key], route: false })}
        >
          <Icon name={help[key] ? 'check' : 'plus'} />
          {label}
        </button>
      ))}
    </span>
  )
}
