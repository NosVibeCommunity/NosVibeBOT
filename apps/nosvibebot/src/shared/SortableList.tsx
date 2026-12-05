import { type ReactNode, useState } from 'react'

interface Props<T> {
  items: T[]
  /** What tells an item apart from the others; stable while it is dragged. */
  keyOf: (item: T) => string | number
  /** Called with the items in their new order once one was dropped somewhere else. */
  onReorder: (items: T[]) => void
  children: (item: T, index: number) => ReactNode
  className?: string
  'aria-label'?: string
}

/** `items` with the one at `from` moved to `to`. */
function moved<T>(items: T[], from: number, to: number): T[] {
  const next = [...items]
  next.splice(to, 0, ...next.splice(from, 1))
  return next
}

/**
 * A list whose rows are put in order by dragging them by their handle. While a row is
 * dragged the others make room for it, so what is seen is what a drop would give.
 */
export function SortableList<T>({ items, keyOf, onReorder, children, className, ...rest }: Props<T>) {
  // Where the dragged row came from and where it is held now.
  const [drag, setDrag] = useState<{ from: number; over: number }>()
  const shown = drag ? moved(items, drag.from, drag.over) : items

  return (
    <ol className={`sortable ${className ?? ''}`} {...rest}>
      {shown.map((item, index) => (
        <li
          key={keyOf(item)}
          data-dragged={(drag && index === drag.over) || undefined}
          onDragOver={(e) => {
            if (!drag) return
            e.preventDefault() // allows the drop
            if (drag.over !== index) setDrag({ ...drag, over: index })
          }}
          onDrop={(e) => {
            e.preventDefault()
            if (drag && drag.from !== drag.over) onReorder(shown)
            setDrag(undefined)
          }}
        >
          <span
            className="grip"
            draggable
            title="Drag to reorder"
            onDragStart={(e) => {
              e.dataTransfer.effectAllowed = 'move'
              // The whole row follows the pointer, not just its handle.
              const row = e.currentTarget.parentElement
              if (row) e.dataTransfer.setDragImage(row, 12, 12)
              setDrag({ from: index, over: index })
            }}
            onDragEnd={() => setDrag(undefined)}
          />
          {children(item, index)}
        </li>
      ))}
    </ol>
  )
}
