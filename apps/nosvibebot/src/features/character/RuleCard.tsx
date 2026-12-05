import type { ReactNode } from 'react'
import { GameIcon } from '../../shared/GameIcon.tsx'
import { Icon } from '@nosvibebot/ui'

interface Props {
  /** The NosVibeBOT and game client whose game files the icon is read from. */
  source: { clientId: string } | undefined
  icon: number
  /** Its place among the rules, where their order matters. */
  order?: number
  title: string
  /** A line under the title: what the rule is about, or what is wrong with it. */
  meta: ReactNode
  enabled: boolean
  /** Without these the rule is only shown. */
  onEnabled?: (enabled: boolean) => void
  onRemove?: () => void
  /** The rule's conditions. */
  children: ReactNode
}

/** One rule of the bot (a skill of the rotation, an item it uses) with its conditions. */
export function RuleCard({ source, icon, order, title, meta, enabled, onEnabled, onRemove, children }: Props) {
  return (
    <div className="rule" data-off={!enabled || undefined}>
      <span className="skill-icon">
        <GameIcon source={source} id={icon} />
        {order !== undefined && <i className="rule-order">{order}</i>}
      </span>
      <span className="skill-name">
        <b>{title}</b>
        <span className="muted">{meta}</span>
      </span>
      <input
        className="switch"
        type="checkbox"
        checked={enabled}
        disabled={!onEnabled}
        onChange={(e) => onEnabled?.(e.target.checked)}
        aria-label={`Use ${title}`}
        title={enabled ? 'Used by the bot' : 'Not used by the bot'}
      />
      {onRemove && (
        <button className="icon-btn" aria-label={`Remove ${title}`} onClick={onRemove}>
          <Icon name="x" />
        </button>
      )}
      {children}
    </div>
  )
}
