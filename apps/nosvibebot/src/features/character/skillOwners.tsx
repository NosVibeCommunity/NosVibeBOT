import type { CompanionKind, SkillRule } from '../../protocol.ts'

/** Who casts a skill of the rotation: the character, or its pet or partner. */
export type SkillOwner = 'character' | CompanionKind

export const SKILL_OWNERS: { owner: SkillOwner; label: string }[] = [
  { owner: 'character', label: 'Character' },
  { owner: 'pet', label: 'Pet' },
  { owner: 'partner', label: 'Partner' },
]

export const CASTER_LABEL: Record<CompanionKind, string> = { pet: 'Pet', partner: 'Partner' }

export const ownerOf = (rule: SkillRule): SkillOwner => rule.caster ?? 'character'

/** Tells rules apart: the same skill may be cast by the character and by a companion. */
export const ruleKey = (rule: SkillRule) => `${ownerOf(rule)}:${rule.vnum}`

/** Switches whose skills are listed: the character's, its pet's or its partner's. */
export function SkillOwnerSwitch({ owner, onOwner }: { owner: SkillOwner; onOwner: (owner: SkillOwner) => void }) {
  return (
    <div className="views" role="tablist" aria-label="Whose skills">
      {SKILL_OWNERS.map(({ owner: each, label }) => (
        <button
          key={each}
          type="button"
          role="tab"
          className="wide"
          aria-pressed={owner === each}
          aria-selected={owner === each}
          onClick={() => onOwner(each)}
        >
          {label}
        </button>
      ))}
    </div>
  )
}
