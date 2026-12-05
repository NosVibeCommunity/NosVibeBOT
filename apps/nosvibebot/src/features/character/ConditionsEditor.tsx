import type { Condition, ConditionMatch, ConditionType } from '../../protocol.ts'
import { Icon } from '@nosvibebot/ui'

interface Kind {
  type: ConditionType
  /** The sentence with its number left out, around which the input is placed. */
  before: string
  after: string
  /** What a new condition of this kind starts with, and the most it can be. */
  initial: number
  max: number
  /** Only makes sense for a skill in a fight. */
  fightOnly?: boolean
}

const PERCENT = { after: '%', max: 100 }

/** Every kind of condition, in the order they are offered. */
const KINDS: Kind[] = [
  { type: 'player_hp_below', before: 'Player HP below', initial: 50, ...PERCENT },
  { type: 'player_hp_above', before: 'Player HP above', initial: 50, ...PERCENT },
  { type: 'player_mp_below', before: 'Player MP below', initial: 50, ...PERCENT },
  { type: 'player_mp_above', before: 'Player MP above', initial: 50, ...PERCENT },
  { type: 'partner_hp_below', before: 'Partner HP below', initial: 50, ...PERCENT },
  { type: 'partner_mp_below', before: 'Partner MP below', initial: 50, ...PERCENT },
  { type: 'pet_hp_below', before: 'Pet HP below', initial: 50, ...PERCENT },
  { type: 'pet_mp_below', before: 'Pet MP below', initial: 50, ...PERCENT },
  { type: 'every', before: 'Every', after: 'seconds', initial: 30, max: 86_400 },
  { type: 'enemies_more_than', before: 'More than', after: 'enemies in range', initial: 2, max: 255, fightOnly: true },
  { type: 'enemies_fewer_than', before: 'Fewer than', after: 'enemies in range', initial: 2, max: 255, fightOnly: true },
  { type: 'target_hp_above', before: 'Target HP above', initial: 50, fightOnly: true, ...PERCENT },
  { type: 'target_hp_below', before: 'Target HP below', initial: 50, fightOnly: true, ...PERCENT },
]

const kindOf = (type: ConditionType) => KINDS.find((kind) => kind.type === type) ?? KINDS[0]!

/** A condition in words, such as "Player HP below 40%". */
export function conditionText(condition: Condition): string {
  const kind = kindOf(condition.type)
  return kind.after === '%' ? `${kind.before} ${condition.value}%` : `${kind.before} ${condition.value} ${kind.after}`
}

/** Whether a condition limits how often a rule applies rather than being a reason for it. */
const isLimit = (condition: Condition) => condition.type === 'every'

const WORD: Record<ConditionMatch, string> = { all: 'and', any: 'or' }

/** The conditions of a rule in words, such as "Player HP below 40% or Pet HP below 30%, every 5 seconds". */
export function conditionsText(conditions: Condition[], match: ConditionMatch = 'all'): string {
  const reasons = conditions.filter((condition) => !isLimit(condition)).map(conditionText)
  const limits = conditions.filter(isLimit).map(conditionText)
  return [reasons.join(` ${WORD[match]} `), ...limits].filter(Boolean).join(', ')
}

interface Props {
  conditions: Condition[]
  onChange: (conditions: Condition[]) => void
  /** How the conditions combine; `every` holds back the rule either way. */
  match: ConditionMatch
  onMatch: (match: ConditionMatch) => void
  /** Whether the conditions about enemies and the target are offered: they are for skills. */
  inFight: boolean
  /** What the rule does while it has no conditions. */
  whenEmpty: string
}

/**
 * The conditions of one rule: all of them must hold for the rule to apply, or one is enough.
 * The word between two of them switches which. A limit (`every`) holds back the rule either way.
 */
export function ConditionsEditor({ conditions, onChange, match, onMatch, inFight, whenEmpty }: Props) {
  const offered = KINDS.filter((kind) => inFight || !kind.fightOnly)
  const replace = (index: number, condition: Condition) => onChange(conditions.map((old, i) => (i === index ? condition : old)))
  const other: ConditionMatch = match === 'all' ? 'any' : 'all'

  /** What stands before the condition at `index`: the word that switches the match between two reasons. */
  const joiner = (index: number) => {
    const condition = conditions[index]!
    const reasonBefore = conditions.slice(0, index).some((before) => !isLimit(before))
    if (isLimit(condition) || !reasonBefore) return <em>and</em>
    return (
      <button
        type="button"
        className="joiner"
        title={other === 'any' ? 'Switch to "or": one of these is enough' : 'Switch to "and": all of these must hold'}
        aria-label={`Conditions combine with "${WORD[match]}"; switch to "${WORD[other]}"`}
        onClick={() => onMatch(other)}
      >
        {WORD[match]}
      </button>
    )
  }

  return (
    <div className="conditions">
      {conditions.length === 0 && <span className="muted">{whenEmpty}</span>}
      {conditions.map((condition, index) => {
        const kind = kindOf(condition.type)
        return (
          // Conditions have no identity of their own; their place in the rule is one.
          <span key={index} className="condition">
            {index > 0 && joiner(index)}
            <select
              className="field"
              aria-label="Condition"
              value={condition.type}
              onChange={(e) => {
                const next = kindOf(e.target.value as ConditionType)
                replace(index, { type: next.type, value: Math.min(condition.value, next.max) })
              }}
            >
              {offered.map((option) => (
                <option key={option.type} value={option.type}>
                  {option.before} … {option.after}
                </option>
              ))}
            </select>
            <input
              className="field"
              type="number"
              aria-label="Value"
              min={0}
              max={kind.max}
              value={condition.value}
              onChange={(e) => {
                const value = Math.round(Number(e.target.value))
                if (Number.isFinite(value)) replace(index, { ...condition, value: Math.max(0, Math.min(kind.max, value)) })
              }}
            />
            <span className="muted">{kind.after}</span>
            <button
              className="icon-btn"
              aria-label="Remove this condition"
              onClick={() => onChange(conditions.filter((_, i) => i !== index))}
            >
              <Icon name="x" />
            </button>
          </span>
        )
      })}
      <select
        className="field add"
        aria-label="Add a condition"
        value=""
        onChange={(e) => {
          const kind = kindOf(e.target.value as ConditionType)
          onChange([...conditions, { type: kind.type, value: kind.initial }])
        }}
      >
        <option value="">+ Condition</option>
        {offered.map((option) => (
          <option key={option.type} value={option.type}>
            {option.before} … {option.after}
          </option>
        ))}
      </select>
    </div>
  )
}
