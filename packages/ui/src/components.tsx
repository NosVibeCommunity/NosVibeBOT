// The parts the window of NosVibeBOT is made of, for the UI of a plugin to be made of the
// same: each is the plain HTML element with the class base.css styles, and takes what that
// element takes. A plugin lays them out with a stylesheet of its own (a CSS module) and the
// colours and sizes of tokens.css.

import type { ComponentProps, ReactNode } from 'react'
import { Icon } from './Icon.tsx'

const classes = (...names: (string | false | undefined)[]) => names.filter(Boolean).join(' ')

interface ButtonProps extends ComponentProps<'button'> {
  /** `go` starts something, `stop` ends it, `line` is what a form is sent with; without one it is a quiet button. */
  tone?: 'go' | 'line' | 'stop'
  small?: boolean
}

export function Button({ tone, small, className, ...rest }: ButtonProps) {
  // A button that stops something is drawn as an outline in the colour of stopping.
  const look = tone === 'stop' ? 'btn-line btn-stop' : tone && `btn-${tone}`
  return <button type="button" {...rest} className={classes('btn', look, small && 'small', className)} />
}

/** A button that is an icon alone. `label` says what it does, to those who cannot see it too. */
export function IconButton({ label, className, children, ...rest }: ComponentProps<'button'> & { label: string }) {
  return (
    <button type="button" title={label} {...rest} aria-label={label} className={classes('icon-btn', className)}>
      {children}
    </button>
  )
}

/** A small button, of a row of them. With `pressed` it is one that stays on or off. */
export function Chip({ pressed, className, ...rest }: ComponentProps<'button'> & { pressed?: boolean }) {
  return <button type="button" {...rest} aria-pressed={pressed} className={classes('chip', className)} />
}

interface FieldProps extends ComponentProps<'input'> {
  /** Takes the room its row has left. */
  grow?: boolean
  /** For what is read letter by letter: a packet, an address. */
  mono?: boolean
}

export function Field({ grow, mono, className, ...rest }: FieldProps) {
  return <input spellCheck={false} {...rest} className={classes('field', grow && 'grow', mono && 'mono', className)} />
}

export function Select({ className, ...rest }: ComponentProps<'select'>) {
  return <select {...rest} className={classes('field', className)} />
}

/** A field to look for something in what is shown. */
export function Search({ value, onChange, placeholder }: { value: string; onChange: (value: string) => void; placeholder?: string }) {
  return (
    <label className="search">
      <Icon name="search" />
      <input value={value} onChange={(e) => onChange(e.target.value)} placeholder={placeholder} />
    </label>
  )
}

/** The row of what can be done about a page, above it. `end` stands at its far side. */
export function Toolbar({ children, end }: { children?: ReactNode; end?: ReactNode }) {
  return (
    <div className="command">
      {children}
      {end && <div className="right">{end}</div>}
    </div>
  )
}

/** A line between two parts of a toolbar. */
export function Divider() {
  return <span className="divider" />
}

interface SegmentedProps<T extends string> {
  /** What is chosen between, to those who cannot see it. */
  label: string
  value: T
  options: { value: T; label: string }[]
  onChange: (value: T) => void
}

/** A choice of one among a few, all of them in sight. */
export function Segmented<T extends string>({ label, value, options, onChange }: SegmentedProps<T>) {
  return (
    <div className="views" role="group" aria-label={label}>
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          className="wide"
          aria-pressed={option.value === value}
          onClick={() => onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  )
}

/** Something that is on or off. */
export function Switch({ className, ...rest }: Omit<ComponentProps<'input'>, 'type'>) {
  return <input {...rest} type="checkbox" role="switch" className={classes('switch', className)} />
}

/** What is said to the player about what is shown: that it failed (`bad`), may fail (`warn`) or went well (`ok`). */
export function Notice({ tone, children }: { tone?: 'ok' | 'warn' | 'bad'; children: ReactNode }) {
  return (
    <p className="notice-line" data-tone={tone}>
      {children}
    </p>
  )
}

/** What stands where there is nothing to show yet. */
export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="empty">
      <b>{title}</b>
      {children && <p>{children}</p>}
    </div>
  )
}
