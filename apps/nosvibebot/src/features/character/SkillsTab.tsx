import { type CSSProperties, useEffect, useState } from 'react'
import { type Character, sourceOf } from '../party/party.ts'
import type { Skill, SkillRule } from '../../protocol.ts'
import { GameIcon } from '../../shared/GameIcon.tsx'
import { Icon } from '@nosvibebot/ui'
import { SortableList } from '../../shared/SortableList.tsx'
import { ConditionsEditor } from './ConditionsEditor.tsx'
import { RuleCard } from './RuleCard.tsx'
import { CASTER_LABEL, type SkillOwner, SkillOwnerSwitch, ownerOf, ruleKey } from './skillOwners.tsx'
import { type SkillsSnapshot, useSkills } from './queries.ts'

/** How often the skills are asked for while this tab is shown. */
const REFRESH_MS = 1000
/** How often running cooldowns are redrawn in between. */
const TICK_MS = 100

/** What is left of a skill's cooldown now, in milliseconds; 0 once it is ready. */
function remainingOf(skill: Skill, snapshot: SkillsSnapshot, now: number): number {
  // `now` may be older than the snapshot for a moment: the clock only ticks while something cools down.
  return skill.cooldown ? Math.max(0, skill.cooldown.remainingMs - Math.max(0, now - snapshot.at)) : 0
}

const formatSeconds = (ms: number) => (ms >= 10_000 ? `${Math.ceil(ms / 1000)} s` : `${(ms / 1000).toFixed(1)} s`)

/** Why the bot cannot cast a skill, if it cannot. */
function obstacleOf(skill: Skill, owner: SkillOwner): string | undefined {
  if (!skill.castable) return owner === 'character' ? 'Not a skill to cast' : `Not cast by the ${owner}'s keys`
  if (skill.target === 'cell') return 'Cast on a place, which the bot cannot choose'
  if (skill.target === undefined) return 'Cast in a way this version does not know'
  return undefined
}

/** How far a skill reaches, in a few words; nothing for a skill that is not at hand. */
function reachOf(skill: Skill | undefined, owner: SkillOwner): string {
  if (!skill) return ''
  if (skill.range > 0) return `Reaches ${skill.range} ${skill.range === 1 ? 'cell' : 'cells'}`
  return owner === 'character' ? 'Cast on the character' : `Cast by the ${owner} on itself`
}

/** The skills of the character, its pet or its partner as last read; `undefined` while not read or not out. */
function skillsOf(snapshot: SkillsSnapshot | undefined, owner: SkillOwner): Skill[] | undefined {
  if (!snapshot) return undefined
  if (owner === 'character') return snapshot.skills
  return snapshot.companions.find((companion) => companion.kind === owner)?.skills
}

/** The current time, updated every `TICK_MS` while `running`. */
function useNow(running: boolean): number {
  const [now, setNow] = useState(() => performance.now())
  useEffect(() => {
    if (!running) return
    const timer = setInterval(() => setNow(performance.now()), TICK_MS)
    return () => clearInterval(timer)
  }, [running])
  return now
}

interface Props {
  character: Character
  /** The rotation, and what replaces it. */
  rules: SkillRule[]
  setRules: (rules: SkillRule[]) => void
}

/**
 * The skills the character, its pet and its partner have, and the ones the bot casts: in
 * which order, and when. The rotation is one list, whoever casts each skill.
 */
export function SkillsTab({ character, rules, setRules }: Props) {
  const [owner, setOwner] = useState<SkillOwner>('character')
  const snapshot = useSkills(character, REFRESH_MS)
  const available = skillsOf(snapshot, owner)
  const now = useNow(available?.some((skill) => skill.cooldown) ?? false)
  const source = sourceOf(character)

  const patch = (key: string, change: Partial<SkillRule>) =>
    setRules(rules.map((rule) => (ruleKey(rule) === key ? { ...rule, ...change } : rule)))

  /** What the card of a rule says under its name. */
  const metaOf = (rule: SkillRule) => {
    const caster = ownerOf(rule)
    const by = rule.caster ? `${CASTER_LABEL[rule.caster]} · ` : ''
    if (!snapshot) return by.slice(0, -3)
    const skills = skillsOf(snapshot, caster)
    if (!skills) return `${by}Only while the ${caster} is out`
    const skill = skills.find((each) => each.vnum === rule.vnum)
    if (!skill) return `${by}The ${caster} does not have this skill now`
    return by + reachOf(skill, caster)
  }

  return (
    <div className="split picker">
      <section className="pane">
        <h3>
          Rotation
          {rules.length > 0 && <span className="count">{rules.length}</span>}
        </h3>
        <p className="pane-note">
          For every cast the bot takes the first skill from the top that is ready and whose conditions hold, whether the character, its pet
          or its partner casts it.
        </p>
        <div className="pane-scroll">
          {rules.length === 0 ? (
            <p className="pane-empty">
              <b>No skills yet</b>
              Add them from the skills of the character, its pet and its partner, the most important first.
            </p>
          ) : (
            <SortableList items={rules} keyOf={ruleKey} onReorder={setRules} aria-label="Skill rotation">
              {(rule, index) => (
                <RuleCard
                  source={source}
                  icon={rule.icon}
                  order={index + 1}
                  title={rule.name || `Skill ${rule.vnum}`}
                  meta={metaOf(rule)}
                  enabled={rule.enabled}
                  onEnabled={(enabled) => patch(ruleKey(rule), { enabled })}
                  onRemove={() => setRules(rules.filter((other) => ruleKey(other) !== ruleKey(rule)))}
                >
                  <ConditionsEditor
                    conditions={rule.conditions}
                    onChange={(conditions) => patch(ruleKey(rule), { conditions })}
                    match={rule.match ?? 'all'}
                    onMatch={(match) => patch(ruleKey(rule), { match })}
                    inFight
                    whenEmpty="Cast whenever it is ready"
                  />
                </RuleCard>
              )}
            </SortableList>
          )}
        </div>
      </section>

      <section className="pane">
        <h3>
          Skills of the {owner}
          <span className="end">
            <SkillOwnerSwitch owner={owner} onOwner={setOwner} />
          </span>
        </h3>
        <div className="pane-scroll">
          {!snapshot ? (
            <p className="pane-empty">Reading the skills…</p>
          ) : !available ? (
            <p className="pane-empty">
              <b>No {owner} is out</b>
              Call it out in the game to see its skills. Its skills in the rotation are cast whenever it is out.
            </p>
          ) : available.length === 0 ? (
            <p className="pane-empty">The game shows no skills for this {owner}.</p>
          ) : (
            <ul className="entries">
              {available.map((skill) => {
                const remaining = remainingOf(skill, snapshot, now)
                const left = skill.cooldown && remaining > 0 ? remaining / skill.cooldown.totalMs : 0
                const obstacle = obstacleOf(skill, owner)
                const used = rules.some((rule) => rule.vnum === skill.vnum && ownerOf(rule) === owner)
                const name = skill.name || `Skill ${skill.vnum}`
                const rule: SkillRule = { vnum: skill.vnum, name: skill.name, icon: skill.icon, enabled: true, conditions: [] }
                if (owner !== 'character') rule.caster = owner
                return (
                  <li
                    key={`${skill.vnum}-${skill.castId}`}
                    data-cooling={remaining > 0 || undefined}
                    data-off={obstacle !== undefined || undefined}
                  >
                    <span className="skill-icon" style={{ '--left': left } as CSSProperties}>
                      <GameIcon source={source} id={skill.icon} />
                    </span>
                    <span className="skill-name">
                      <b>{name}</b>
                      <span className="muted">{obstacle ?? reachOf(skill, owner)}</span>
                    </span>
                    {remaining > 0 && <span className="skill-state">{formatSeconds(remaining)}</span>}
                    {obstacle === undefined && (
                      <button
                        className="icon-btn add"
                        disabled={used}
                        aria-label={used ? `${name} is in the rotation` : `Add ${name} to the rotation`}
                        title={used ? 'In the rotation' : 'Add to the rotation'}
                        onClick={() => setRules([...rules, rule])}
                      >
                        <Icon name={used ? 'check' : 'plus'} />
                      </button>
                    )}
                  </li>
                )
              })}
            </ul>
          )}
        </div>
      </section>
    </div>
  )
}
