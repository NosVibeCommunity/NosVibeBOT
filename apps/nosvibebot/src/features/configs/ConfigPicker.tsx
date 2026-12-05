import { type CSSProperties, useEffect, useRef, useState } from 'react'
import type { Config, OwnedConfig } from '../../protocol.ts'
import { type Source, summaryOf } from './ConfigContent.tsx'
import { GameIcon, MonsterIcon } from '../../shared/GameIcon.tsx'
import { Icon } from '@nosvibebot/ui'

/** How many icons a glimpse of a config shows before it says how many more there are. */
const GLIMPSE_ICONS = 9

/** A look at what a config holds: the icons of its skills, items or monsters, or its packets. */
export function ConfigGlimpse({ config, source }: { config: Config; source: Source }) {
  let icons: { key: number; icon: React.ReactNode; off?: boolean }[] = []
  switch (config.kind) {
    case 'skills':
    case 'items':
      icons = config.config.rules.map((rule) => ({
        key: rule.vnum,
        icon: <GameIcon source={source} id={rule.icon} />,
        off: !rule.enabled,
      }))
      break
    case 'combat': {
      // What is fought first, then the list the filter is about.
      const kinds = [
        ...config.config.priority,
        ...config.config.monsters.filter((kind) => !config.config.priority.some((p) => p.vnum === kind.vnum)),
      ]
      icons = kinds.map((kind) => ({
        key: kind.vnum,
        icon: <MonsterIcon source={source} vnum={kind.vnum} icon={kind.icon} name={kind.name} />,
        off: config.config.filter === 'blacklist' && config.config.monsters.some((m) => m.vnum === kind.vnum),
      }))
      break
    }
    case 'drops':
      icons = config.config.items.map((item) => ({
        key: item.vnum,
        icon: <GameIcon source={source} id={item.icon ?? 0} />,
        off: config.config.filter === 'blacklist',
      }))
      break
    case 'packets':
      return config.config.blocked.length > 0 ? (
        <span className="glimpse glimpse-text">
          {config.config.blocked.map((rule) => (
            <code key={`${rule.direction} ${rule.header}`}>
              {rule.direction === 'sent' ? '↑' : '↓'} {rule.header}
            </code>
          ))}
        </span>
      ) : null
    case 'route':
      return null
  }
  if (icons.length === 0) return null
  return (
    <span className="glimpse">
      {icons.slice(0, GLIMPSE_ICONS).map(({ key, icon, off }) => (
        <span key={key} className="glimpse-icon" data-off={off || undefined}>
          {icon}
        </span>
      ))}
      {icons.length > GLIMPSE_ICONS && <span className="glimpse-more">+{icons.length - GLIMPSE_ICONS}</span>}
    </span>
  )
}

interface Props {
  /** What can be chosen. */
  configs: OwnedConfig[]
  chosen: OwnedConfig | undefined
  source: Source
  /** `undefined` for none. */
  onChoose: (id: string | undefined) => void
  /** What choosing none means. */
  none: string
  /** What none is called; "None" by default. */
  noneTitle?: string
  label: string
}

/**
 * Chooses a config, showing what each one holds rather than only its name: what it is in
 * a few words, its description and a glimpse of its skills, items or monsters.
 */
export function ConfigPicker({ configs, chosen, source, onChoose, none, noneTitle = 'None', label }: Props) {
  const [place, setPlace] = useState<CSSProperties>()
  const open = place !== undefined
  const root = useRef<HTMLDivElement>(null)
  const trigger = useRef<HTMLButtonElement>(null)

  const toggle = () => {
    if (open || !trigger.current) return setPlace(undefined)
    const rect = trigger.current.getBoundingClientRect()
    const width = Math.min(Math.max(rect.width, 340), Math.min(560, window.innerWidth - 16))
    const left = Math.max(8, Math.min(rect.left, window.innerWidth - width - 8))
    const spaceBelow = window.innerHeight - rect.bottom - 12
    const above = spaceBelow < 240 && rect.top > spaceBelow
    setPlace(
      above
        ? { left, width, bottom: window.innerHeight - rect.top + 6, maxHeight: Math.min(420, rect.top - 16) }
        : { left, width, top: rect.bottom + 6, maxHeight: Math.min(420, spaceBelow) },
    )
  }

  // Closes on a click elsewhere, Escape, or viewport scroll/resize.
  useEffect(() => {
    if (!open) return
    const away = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setPlace(undefined)
    }
    const escape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      event.stopPropagation() // the dialog around stays open
      setPlace(undefined)
    }
    const onResize = () => setPlace(undefined)
    document.addEventListener('pointerdown', away)
    root.current?.addEventListener('keydown', escape)
    window.addEventListener('resize', onResize)
    const node = root.current
    return () => {
      document.removeEventListener('pointerdown', away)
      node?.removeEventListener('keydown', escape)
      window.removeEventListener('resize', onResize)
    }
  }, [open])

  const choose = (id: string | undefined) => {
    onChoose(id)
    setPlace(undefined)
  }

  return (
    <div className="cfgpick" ref={root}>
      <button
        ref={trigger}
        type="button"
        className="cfgpick-current"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={label}
        onClick={toggle}
      >
        <span className="cfgpick-text">
          <b>{chosen?.name ?? noneTitle}</b>
          <span>{chosen ? summaryOf(chosen) : none}</span>
        </span>
        {chosen && <ConfigGlimpse config={chosen} source={source} />}
        <Icon name="chevron" />
      </button>
      {open && (
        <ul className="cfgpick-list" style={place} role="listbox" aria-label={label}>
          <li role="option" aria-selected={!chosen}>
            <button onClick={() => choose(undefined)}>
              <span className="cfgpick-text">
                <b>{noneTitle}</b>
                <span>{none}</span>
              </span>
            </button>
          </li>
          {configs.map((config) => (
            <li key={config.id} role="option" aria-selected={config.id === chosen?.id}>
              <button onClick={() => choose(config.id)}>
                <span className="cfgpick-text">
                  <b>{config.name}</b>
                  <span>{summaryOf(config)}</span>
                  {config.description && <span className="cfgpick-about">{config.description}</span>}
                </span>
                <ConfigGlimpse config={config} source={source} />
                {config.id === chosen?.id && <Icon name="check" />}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}
