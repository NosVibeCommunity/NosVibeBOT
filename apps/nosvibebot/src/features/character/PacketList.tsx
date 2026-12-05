import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { Packet } from '../../protocol.ts'
import styles from './packets.module.css'

/** Height of one row, in pixels; `.row` in packets.module.css must match. */
const ROW_HEIGHT = 24
/** Rows drawn beyond each edge of the view, so that scrolling never shows a gap. */
const OVERSCAN = 12

const two = (n: number) => String(n).padStart(2, '0')

function formatTime(ms: number): string {
  const d = new Date(ms)
  return `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}.${String(d.getMilliseconds()).padStart(3, '0')}`
}

interface Props {
  packets: Packet[]
  /** `seq` of the packet shown in detail, if any. */
  selected: number | undefined
  onSelect: (packet: Packet) => void
  /** Whether the view sticks to the newest packet. */
  follow: boolean
  /** Called when the user scrolls away from the newest packet, or back to it. */
  onFollow: (follow: boolean) => void
}

/**
 * The log itself. Only the rows in view are in the document, so a log of thousands of
 * packets scrolls as smoothly as a short one.
 */
export function PacketList({ packets, selected, onSelect, follow, onFollow }: Props) {
  const view = useRef<HTMLDivElement>(null)
  const [scrollTop, setScrollTop] = useState(0)
  const [height, setHeight] = useState(0)

  useEffect(() => {
    const element = view.current
    if (!element) return
    const observer = new ResizeObserver(() => setHeight(element.clientHeight))
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  // Stick to the newest packet. Before paint, so that new rows never flash below the fold.
  const newest = packets.at(-1)?.seq
  useLayoutEffect(() => {
    const element = view.current
    if (follow && element) element.scrollTop = element.scrollHeight
  }, [follow, newest, packets.length, height])

  const onScroll = () => {
    const element = view.current
    if (!element) return
    setScrollTop(element.scrollTop)
    const atEnd = element.scrollHeight - element.scrollTop - element.clientHeight < ROW_HEIGHT
    if (atEnd !== follow) onFollow(atEnd)
  }

  const first = Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN)
  const last = Math.min(packets.length, Math.ceil((scrollTop + height) / ROW_HEIGHT) + OVERSCAN)

  return (
    <div className={styles.view} ref={view} onScroll={onScroll} role="log" aria-label="Packets">
      <div style={{ height: packets.length * ROW_HEIGHT }}>
        {packets.slice(first, last).map((packet, index) => (
          <button
            key={packet.seq}
            className={styles.row}
            style={{ top: (first + index) * ROW_HEIGHT }}
            data-direction={packet.direction}
            data-blocked={packet.blocked || undefined}
            aria-pressed={packet.seq === selected}
            onClick={() => onSelect(packet)}
          >
            <time>{formatTime(packet.time)}</time>
            <i title={packet.direction === 'sent' ? 'Sent to the server' : 'Received from the server'}>
              {packet.direction === 'sent' ? '↑' : '↓'}
            </i>
            <span>
              {packet.blocked && <em>blocked</em>}
              {packet.injected && <em className={styles.own}>NosVibeBOT</em>}
              {packet.text}
            </span>
          </button>
        ))}
      </div>
    </div>
  )
}
