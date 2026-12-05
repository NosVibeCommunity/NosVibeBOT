import { type CSSProperties, type PointerEvent, type ReactNode, useEffect, useState } from 'react'
import { useAbout } from '../shared/about.ts'
import { Icon } from '@nosvibebot/ui'
import { hrefOf } from '../shared/router.ts'
import logo from './brand/logo.png'
import { DiscordButton } from './Discord.tsx'
import { UpdateBanner } from './UpdateBanner.tsx'
import { PAGES, type Page, type PageContext, groupsOf } from './registry.tsx'

const SIDEBAR_KEY = 'nosvibebot.sidebar'
/** The pages whose tree the player closed. */
const CLOSED_KEY = 'nosvibebot.sidebar.closed'
const MIN_WIDTH = 200
const MAX_WIDTH = 340
const DEFAULT_WIDTH = 236
const COLLAPSED_WIDTH = 68
/** Dragging the edge further left than this collapses the sidebar. */
const COLLAPSE_BELOW = 150

interface SidebarState {
  width: number
  collapsed: boolean
}

function storedSidebar(): SidebarState {
  try {
    const saved = JSON.parse(localStorage.getItem(SIDEBAR_KEY) ?? '{}') as Partial<SidebarState>
    const width = Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, Number(saved.width) || DEFAULT_WIDTH))
    return { width, collapsed: saved.collapsed === true }
  } catch {
    return { width: DEFAULT_WIDTH, collapsed: false }
  }
}

/** Sidebar width and collapse state, remembered from one run to the next. */
function useSidebar() {
  const [sidebar, setSidebar] = useState(storedSidebar)
  const [resizing, setResizing] = useState(false)

  useEffect(() => {
    try {
      localStorage.setItem(SIDEBAR_KEY, JSON.stringify(sidebar))
    } catch {
      // storage unavailable: the layout just does not persist
    }
  }, [sidebar])

  const startResize = (e: PointerEvent) => {
    e.preventDefault()
    setResizing(true)
    const move = (ev: globalThis.PointerEvent) =>
      setSidebar((prev) =>
        ev.clientX < COLLAPSE_BELOW
          ? { ...prev, collapsed: true }
          : { width: Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, ev.clientX)), collapsed: false },
      )
    const stop = () => {
      setResizing(false)
      window.removeEventListener('pointermove', move)
      window.removeEventListener('pointerup', stop)
    }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', stop)
  }

  return {
    ...sidebar,
    resizing,
    startResize,
    toggle: () => setSidebar((prev) => ({ ...prev, collapsed: !prev.collapsed })),
    reset: () => setSidebar({ width: DEFAULT_WIDTH, collapsed: false }),
  }
}

function storedClosed(): string[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(CLOSED_KEY) ?? '[]')
    return Array.isArray(saved) ? saved.filter((key): key is string => typeof key === 'string') : []
  } catch {
    return []
  }
}

/** Which pages have the pages under them hidden, remembered from one run to the next. Open unless closed. */
function useTrees() {
  const [closed, setClosed] = useState(storedClosed)
  const toggle = (key: string) =>
    setClosed((prev) => {
      const next = prev.includes(key) ? prev.filter((k) => k !== key) : [...prev, key]
      try {
        localStorage.setItem(CLOSED_KEY, JSON.stringify(next))
      } catch {
        // storage unavailable
      }
      return next
    })
  return { isClosed: (key: string) => closed.includes(key), toggle }
}

interface Props {
  /** The page that is shown. */
  page: Page
  /** What the pages are shown with: the numbers next to their labels come from it. */
  context: PageContext
  children: ReactNode
}

/** The app frame: the sidebar, and the page next to it. */
export function Shell({ page, context, children }: Props) {
  const sidebar = useSidebar()
  const trees = useTrees()
  const about = useAbout()

  const brand = (
    <a className="brand-home" href={hrefOf([PAGES[0]!.key])} title="NosVibeBOT">
      <img className="brand-mark" src={logo} alt="" draggable={false} />
      <span className="brand-name">
        NosVibe<b>BOT</b>
      </span>
    </a>
  )

  const width = sidebar.collapsed ? COLLAPSED_WIDTH : sidebar.width
  return (
    <div
      className={`app ${sidebar.collapsed ? 'collapsed' : ''} ${sidebar.resizing ? 'resizing' : ''}`}
      style={{ '--sidebar-w': `${width}px` } as CSSProperties}
    >
      <aside className="sidebar" aria-label="Main navigation">
        <div className="brand">
          {brand}
          <button
            className="icon-btn"
            onClick={sidebar.toggle}
            aria-label={sidebar.collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
            title={sidebar.collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
          >
            <Icon name="panel" />
          </button>
        </div>

        <nav className="nav">
          {groupsOf(PAGES).map((group, i) => (
            <div key={group.heading ?? i} className="nav-group">
              {group.heading && <div className="nav-heading">{group.heading}</div>}
              {group.pages.map((item) => {
                const count = item.count?.(context)
                const children = item.children?.(context) ?? []
                const closed = trees.isClosed(item.key)
                // The page under it that is shown, if one is and its tree is open: the notch is on that one.
                const open = item === page && !closed ? children.find((child) => child.key === context.path[0]) : undefined
                return (
                  <div key={item.key} className="nav-item" data-tree={children.length > 0 || undefined} data-closed={closed || undefined}>
                    <a href={hrefOf([item.key])} title={item.label} aria-current={item === page && !open ? 'page' : undefined}>
                      <Icon name={item.icon} />
                      <span className="label">{item.label}</span>
                      {count !== undefined && (
                        <span className="nav-count" data-empty={count === 0 || undefined}>
                          {count}
                        </span>
                      )}
                    </a>
                    {children.length > 0 && (
                      <button
                        type="button"
                        className="nav-toggle"
                        onClick={() => trees.toggle(item.key)}
                        aria-expanded={!closed}
                        aria-label={`${closed ? 'Expand' : 'Collapse'} ${item.label}`}
                        title={closed ? 'Expand' : 'Collapse'}
                      >
                        <Icon name="chevron" />
                      </button>
                    )}
                    {children.length > 0 && !closed && (
                      <div className="nav-tree">
                        {children.map((child) => (
                          <a
                            key={child.key}
                            className="nav-sub"
                            href={hrefOf([item.key, child.key])}
                            title={child.label}
                            aria-current={child === open ? 'page' : undefined}
                          >
                            <Icon name={child.icon} />
                            <span className="label">{child.label}</span>
                            {child.badge && <span className="nav-count">{child.badge}</span>}
                          </a>
                        ))}
                      </div>
                    )}
                  </div>
                )
              })}
            </div>
          ))}
        </nav>

        <div className="sidebar-foot">
          <UpdateBanner />
          <DiscordButton />
          {about && <small className="sidebar-version">NosVibeBOT {about.version}</small>}
        </div>

        <div
          className="resizer"
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize sidebar"
          onPointerDown={sidebar.startResize}
          onDoubleClick={sidebar.reset}
        />
      </aside>

      <main className="stage">{children}</main>
    </div>
  )
}
