import { BAGS, CHECK_KINDS, checkKindOf } from './model.ts'
import type { BagType, Check, CheckType } from '../../protocol.ts'
import { Icon } from '@nosvibebot/ui'
import { RefPicker } from './pickers.tsx'
import { CmpSelect, MapInput, MonsterList, NotSelect, NumberInput, Select, useEnv } from './inputs.tsx'

interface Props {
  checks: Check[]
  /** Whether one of them is enough, rather than all. */
  any?: boolean
  onChange: (checks: Check[], any: boolean) => void
}

/** What must hold: a list of checks, all of them or any of them. */
export function ChecksEditor({ checks, any = false, onChange }: Props) {
  const { readOnly, characters, self } = useEnv()
  const replace = (index: number, check: Check) =>
    onChange(
      checks.map((old, i) => (i === index ? check : old)),
      any,
    )
  // In a macro of several characters, a check can be about another one of them.
  const others = characters.filter((_, index) => index !== self)

  return (
    <div className="checks">
      {checks.length > 1 && (
        <Select
          label="All or any"
          value={any ? 'any' : 'all'}
          options={[
            ['all', 'All of these hold'],
            ['any', 'Any of these holds'],
          ]}
          onChange={(value) => onChange(checks, value === 'any')}
        />
      )}
      {checks.length === 0 && <span className="muted">Always</span>}
      {checks.map((outer, index) => {
        // A check about another character wraps the check itself.
        const whose = outer.type === 'of' ? outer.character : ''
        const check = outer.type === 'of' ? outer.check : outer
        const wrap = (inner: Check, who = whose): Check => (who ? { type: 'of', character: who, check: inner } : inner)
        return (
          // Checks have no identity of their own; their place is one.
          <div key={index} className="check">
            {index > 0 && <em>{any ? 'or' : 'and'}</em>}
            {(others.length > 0 || whose) && (
              <Select
                label="Whose"
                value={whose}
                options={[
                  ['', 'Its own'],
                  ...others.map((name): [string, string] => [name, `${name}’s`]),
                  ...(whose && !others.includes(whose) ? [[whose, `${whose}’s (no such character)`] as [string, string]] : []),
                ]}
                onChange={(who) => replace(index, wrap(check, who))}
              />
            )}
            <Select
              label="What is checked"
              value={check.type}
              options={CHECK_KINDS.map((kind) => [kind.type, kind.label])}
              onChange={(type: CheckType) => replace(index, wrap(checkKindOf(type).create()))}
            />
            <CheckFields check={check} onChange={(next) => replace(index, wrap(next))} />
            {!readOnly && (
              <button
                className="icon-btn"
                aria-label="Remove this check"
                onClick={() =>
                  onChange(
                    checks.filter((_, i) => i !== index),
                    any,
                  )
                }
              >
                <Icon name="x" />
              </button>
            )}
          </div>
        )
      })}
      {!readOnly && (
        <select
          className="field add"
          aria-label="Add a check"
          value=""
          onChange={(e) => onChange([...checks, checkKindOf(e.target.value as CheckType).create()], any)}
        >
          <option value="">+ Check</option>
          {CHECK_KINDS.map((kind) => (
            <option key={kind.type} value={kind.type}>
              {kind.label}
            </option>
          ))}
        </select>
      )}
    </div>
  )
}

/** The inputs of one check, after what it checks. */
function CheckFields({ check, onChange }: { check: Check; onChange: (check: Check) => void }) {
  const compared = (max: number, unit?: string) =>
    'cmp' in check && (
      <>
        <CmpSelect value={check.cmp} onChange={(cmp) => onChange({ ...check, cmp })} />
        <NumberInput label="Value" value={check.value} max={max} wide={max > 1000} onChange={(value) => onChange({ ...check, value })} />
        {unit && <span className="muted">{unit}</span>}
      </>
    )
  const radius = 'radius' in check && (
    <>
      <span className="muted">within</span>
      <NumberInput label="Radius in cells" value={check.radius} max={100} onChange={(r) => onChange({ ...check, radius: r } as Check)} />
      <span className="muted">cells</span>
    </>
  )

  switch (check.type) {
    case 'player_hp':
    case 'player_mp':
    case 'pet_hp':
    case 'partner_hp':
      return <>{compared(100, '%')}</>
    case 'player_level':
      return <>{compared(99)}</>
    case 'gold':
      return <>{compared(2_000_000_000)}</>
    case 'free_slots':
      return (
        <>
          <span className="muted">in</span>
          <Select
            label="Bag"
            value={check.bag}
            options={BAGS.map((bag): [BagType, string] => [bag, bag])}
            onChange={(bag) => onChange({ ...check, bag })}
          />
          {compared(200)}
        </>
      )
    case 'item_count':
      return (
        <>
          <RefPicker kind="item" value={check.item} onChange={(item) => onChange({ ...check, item })} />
          {compared(1_000_000)}
        </>
      )
    case 'monsters_around':
      return (
        <>
          {radius}
          {compared(200)}
          <MonsterList monsters={check.monsters ?? []} onChange={(monsters) => onChange({ ...check, monsters })} />
        </>
      )
    case 'players_around':
    case 'items_around':
      return (
        <>
          {radius}
          {compared(200)}
        </>
      )
    case 'on_map':
      return (
        <>
          <NotSelect not={check.not} yes="is" no="is not" onChange={(not) => onChange({ ...check, not })} />
          <MapInput mapId={check.mapId} mapName={check.mapName} onChange={(map) => onChange({ ...check, ...map })} />
        </>
      )
    case 'skill_ready':
      return (
        <>
          <RefPicker kind="skill" value={check.skill} onChange={(skill) => onChange({ ...check, skill })} />
          <NotSelect not={check.not} yes="is ready" no="is not ready" onChange={(not) => onChange({ ...check, not })} />
        </>
      )
    case 'bot_running':
    case 'resting':
    case 'dead':
      return <NotSelect not={check.not} yes="yes" no="no" onChange={(not) => onChange({ ...check, not })} />
    case 'of':
      return <CheckFields check={check.check} onChange={(inner) => onChange({ ...check, check: inner })} />
  }
}
