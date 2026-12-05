interface ToggleProps {
  label: string
  /** What switching it on means, under the label. */
  hint?: string
  checked: boolean
  /** Without it the setting is only shown. */
  onChange?: (checked: boolean) => void
}

/** A setting that is on or off. */
export function Toggle({ label, hint, checked, onChange }: ToggleProps) {
  return (
    <label className="toggle" data-readonly={!onChange || undefined}>
      <span>
        {label}
        {hint && <small>{hint}</small>}
      </span>
      <input className="switch" type="checkbox" checked={checked} disabled={!onChange} onChange={(e) => onChange?.(e.target.checked)} />
    </label>
  )
}

interface NumberSettingProps {
  label: string
  /** What the number counts, after the field. */
  unit: string
  value: number
  min?: number
  max: number
  step?: number
  /** Without it the setting is only shown. */
  onChange?: (value: number) => void
}

/** A setting that is a number from `min` (0 unless given) to `max`. */
export function NumberSetting({ label, unit, value, min = 0, max, step = 1, onChange }: NumberSettingProps) {
  return (
    <label className="number">
      {label}
      <span>
        <input
          className="field"
          type="number"
          min={min}
          max={max}
          step={step}
          value={value}
          disabled={!onChange}
          onChange={(e) => {
            const next = Number(e.target.value)
            if (Number.isFinite(next)) onChange?.(Math.max(min, Math.min(max, next)))
          }}
        />
        {unit}
      </span>
    </label>
  )
}
