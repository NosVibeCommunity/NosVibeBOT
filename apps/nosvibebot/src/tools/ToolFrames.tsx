import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { commands } from '../bridge/commands.ts'
import type { ToolView } from '../protocol.ts'
import { openRoute } from '../shared/router.ts'
import { DENIED_FEATURES, EMBED_VERSION, SANDBOX, type ToPage, type Tone, mayNavigate, readMessage, themeOf } from './embed.ts'

/** What the page of a tool said about itself, for the window to show next to its name. */
export interface ToolSaid {
  title?: string
  badge?: string
}

interface Toast {
  key: number
  /** The id of the tool whose page said it, and its name, shown with it. */
  tool: string
  name: string
  text: string
  tone: Tone
}

const TOAST_MS = 6000
/** A page that says more than this many things at once is not shown the rest. */
const TOASTS_PER_TOOL = 3

interface Props {
  tools: ToolView[]
  /** The id of the tool whose page is shown, if one is. */
  shown: string | undefined
  /** The pages of the window a page may send it to. */
  pages: string[]
  onSaid: (tool: string, said: ToolSaid) => void
}

/**
 * The pages of the tools, each in a frame of its own (docs/EMBEDDING.md). A page that was
 * opened stays loaded while another page of the window is shown, hidden: it keeps what it
 * was doing, and can say so in the sidebar. It goes when its tool leaves.
 */
export function ToolFrames({ tools, shown, pages, onSaid }: Props) {
  const [opened, setOpened] = useState<string[]>([])
  const [toasts, setToasts] = useState<Toast[]>([])
  const serving = tools.filter((tool) => tool.page !== null)

  // The page shown is opened, if it is there; a tool that left takes its page with it,
  // and opened again, it loads anew. One update for both, so they never undo each other.
  useEffect(() => {
    const live = opened.filter((id) => serving.some((tool) => tool.id === id))
    if (shown && !live.includes(shown) && serving.some((tool) => tool.id === shown)) live.push(shown)
    if (live.length !== opened.length || live.some((id, i) => id !== opened[i])) setOpened(live)
  }, [shown, opened, serving])

  const lastToast = useRef(0)
  // The toasts shown, as they are known at once: a page that says more is told nothing,
  // and costs nothing either.
  const shownToasts = useRef<Toast[]>([])
  const toast = (tool: ToolView, text: string, tone: Tone) => {
    if (shownToasts.current.filter((t) => t.tool === tool.id).length >= TOASTS_PER_TOOL) return
    const added: Toast = { key: ++lastToast.current, tool: tool.id, name: tool.name, text, tone }
    shownToasts.current = [...shownToasts.current, added]
    setToasts(shownToasts.current)
    setTimeout(() => {
      shownToasts.current = shownToasts.current.filter((t) => t.key !== added.key)
      setToasts(shownToasts.current)
    }, TOAST_MS)
  }

  const framed = serving.filter((tool) => opened.includes(tool.id))
  return (
    <>
      <div className="tool-frames" hidden={!framed.some((tool) => tool.id === shown)}>
        {framed.map((tool) => (
          <ToolFrame
            // Another connection of the tool is another page: loaded anew.
            key={`${tool.id} ${tool.page}`}
            tool={tool}
            visible={tool.id === shown}
            onSaid={(said) => onSaid(tool.id, said)}
            onToast={(text, tone) => toast(tool, text, tone)}
            onNavigate={(route) => mayNavigate(route, pages) && openRoute(route)}
          />
        ))}
      </div>
      {toasts.length > 0 && (
        <div className="tool-toasts" role="status">
          {toasts.map((t) => (
            <p key={t.key} className="notice-line" data-tone={t.tone === 'good' ? 'ok' : t.tone === 'bad' ? 'bad' : undefined}>
              {/* Whose words these are: a page cannot pass itself off as NosVibeBOT. */}
              <b>{t.name}:</b> {t.text}
            </p>
          ))}
        </div>
      )}
    </>
  )
}

interface FrameProps {
  tool: ToolView
  visible: boolean
  onSaid: (said: ToolSaid) => void
  onToast: (text: string, tone: Tone) => void
  onNavigate: (route: string[]) => void
}

function ToolFrame({ tool, visible, onSaid, onToast, onNavigate }: FrameProps) {
  const frame = useRef<HTMLIFrameElement>(null)
  const [page, setPage] = useState<{ url: string; origin: string } | { failure: string }>()
  // What the handlers below see, without the listener being made anew for each of them.
  const latest = useRef({ visible, onSaid, onToast, onNavigate })
  latest.current = { visible, onSaid, onToast, onNavigate }

  useEffect(() => {
    let current = true
    // The page of the connection this frame is for, and no later one.
    commands.toolPage(tool.id, tool.page ?? 0).then(
      (url) => current && setPage({ url, origin: new URL(url).origin }),
      (e: Error) => current && setPage({ failure: e.message }),
    )
    return () => {
      current = false
    }
  }, [tool.id, tool.page])

  const origin = page && 'origin' in page ? page.origin : undefined
  const post = (message: ToPage) => {
    if (origin) frame.current?.contentWindow?.postMessage(message, origin)
  }
  const postRef = useRef(post)
  postRef.current = post

  // Listening before the frame's page can say `ready`: it says it once.
  useLayoutEffect(() => {
    if (!origin) return
    const said: ToolSaid = {}
    const listen = (e: MessageEvent) => {
      // Only this frame, at the page it was given: not another frame, not where it went since.
      if (e.source !== frame.current?.contentWindow || e.origin !== origin) return
      const message = readMessage(e.data)
      if (!message) return
      switch (message.type) {
        case 'ready':
          postRef.current(themeOf(getComputedStyle(document.documentElement)))
          postRef.current({ nosvibebot: EMBED_VERSION, type: 'visibility', visible: latest.current.visible })
          break
        case 'title':
          said.title = message.title ?? undefined
          latest.current.onSaid({ ...said })
          break
        case 'badge':
          said.badge = message.badge ?? undefined
          latest.current.onSaid({ ...said })
          break
        case 'toast':
          latest.current.onToast(message.text, message.tone)
          break
        case 'navigate':
          // Only from the page in sight: a hidden one does not move the window.
          if (latest.current.visible) latest.current.onNavigate(message.route)
          break
      }
    }
    window.addEventListener('message', listen)
    return () => {
      window.removeEventListener('message', listen)
      latest.current.onSaid({})
    }
  }, [origin])

  useEffect(() => {
    postRef.current({ nosvibebot: EMBED_VERSION, type: 'visibility', visible })
  }, [visible])

  return (
    <div className="tool-frame" hidden={!visible}>
      {page && 'failure' in page ? (
        <div className="empty spaced">
          <b>{tool.name} shows no page</b>
          <p>{page.failure}</p>
        </div>
      ) : (
        page && (
          <iframe
            ref={frame}
            title={`The page of ${tool.name}`}
            src={page.url}
            sandbox={SANDBOX}
            allow={DENIED_FEATURES}
            referrerPolicy="no-referrer"
          />
        )
      )}
    </div>
  )
}
