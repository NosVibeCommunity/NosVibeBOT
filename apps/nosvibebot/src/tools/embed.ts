// What NosVibeBOT's window and the page of a tool say to each other (docs/EMBEDDING.md):
// a few small messages over `postMessage`, and nothing else. The page gets no data and no
// way to call NosVibeBOT: what it shows of the game, its own program fetches.
//
// The page's side is @nosvibebot/embed (packages/embed).

/** The version of the messages; every message carries it as `nosvibebot`. */
export const EMBED_VERSION = 1

/** What a page may tell the window. */
export type FromPage =
  /** It listens: the window answers with the theme and whether the page is seen. */
  | { type: 'ready' }
  /** What it shows right now, next to its name in the window's header; null for nothing. */
  | { type: 'title'; title: string | null }
  /** A short mark next to its name in the sidebar (a count, say); null for none. */
  | { type: 'badge'; badge: string | null }
  /** A line the window shows for a moment, under the tool's name. */
  | { type: 'toast'; text: string; tone: Tone }
  /** Go to a page of the window: one of its pages, by its route. */
  | { type: 'navigate'; route: string[] }

export type Tone = 'info' | 'good' | 'bad'

/** What the window tells a page. */
export type ToPage =
  | { nosvibebot: typeof EMBED_VERSION; type: 'theme'; scheme: 'dark'; tokens: Record<string, string> }
  | { nosvibebot: typeof EMBED_VERSION; type: 'visibility'; visible: boolean }

export const LIMITS = { title: 80, badge: 8, toast: 200, routePart: 64 }

/** Control characters, and those that reorder text: U+061C, U+200E/F, U+2028/9, U+202A to U+202E, U+2066 to U+2069. */
const HIDDEN = /[\p{Cc}\u{061c}\u{200e}\u{200f}\u{2028}\u{2029}\u{202a}-\u{202e}\u{2066}-\u{2069}]/u

/**
 * What the window shows of a page's words: one line, as long as it may be, and nothing
 * that turns text around or hides it (as a tool's name is checked, crates/runtime/src/tools/book.rs).
 */
function line(value: unknown, most: number): string | undefined {
  if (typeof value !== 'string') return undefined
  const text = value.trim()
  if (!text || [...text].length > most || HIDDEN.test(text)) return undefined
  return text
}

/** A message of a page, if it is one the window takes; anything else is not answered. */
export function readMessage(data: unknown): FromPage | undefined {
  if (typeof data !== 'object' || data === null) return undefined
  const message = data as Record<string, unknown>
  if (message.nosvibebot !== EMBED_VERSION) return undefined
  switch (message.type) {
    case 'ready':
      return { type: 'ready' }
    case 'title': {
      if (message.title === null) return { type: 'title', title: null }
      const title = line(message.title, LIMITS.title)
      return title === undefined ? undefined : { type: 'title', title }
    }
    case 'badge': {
      if (message.badge === null) return { type: 'badge', badge: null }
      const badge =
        typeof message.badge === 'number' && Number.isInteger(message.badge) && message.badge >= 0 && message.badge <= 9999
          ? String(message.badge)
          : line(message.badge, LIMITS.badge)
      return badge === undefined ? undefined : { type: 'badge', badge }
    }
    case 'toast': {
      const text = line(message.text, LIMITS.toast)
      const tone = message.tone === undefined ? 'info' : message.tone
      if (text === undefined || (tone !== 'info' && tone !== 'good' && tone !== 'bad')) return undefined
      return { type: 'toast', text, tone }
    }
    case 'navigate': {
      const route = message.route
      if (!Array.isArray(route) || route.length < 1 || route.length > 2) return undefined
      const parts = route.map((part: unknown) => line(part, LIMITS.routePart))
      if (parts.some((part) => part === undefined || !/^[\w.-]+$/.test(part))) return undefined
      return { type: 'navigate', route: parts as string[] }
    }
    default:
      return undefined
  }
}

/** Whether a page may send the window to a route: one of the window's pages, and no further in than one step. */
export const mayNavigate = (route: string[], pages: string[]) => pages.includes(route[0]!)

/** The design tokens a page gets (packages/ui/src/tokens.css), as `--np-<name>` there. */
export const TOKENS = [
  'shell',
  'panel',
  'surface',
  'card',
  'card-hi',
  'elevated',
  'line',
  'line-soft',
  'line-hi',
  'text',
  'muted',
  'faint',
  'accent',
  'accent-hi',
  'accent-ink',
  'go',
  'go-ink',
  'warn',
  'bad',
  'radius-sm',
  'radius-md',
  'radius-lg',
  'radius-xl',
  'font-ui',
  'font-display',
  'font-mono',
] as const

/** The theme of the window, as a page gets it. */
export function themeOf(style: Pick<CSSStyleDeclaration, 'getPropertyValue'>): ToPage {
  const tokens: Record<string, string> = {}
  for (const name of TOKENS) {
    const value = style.getPropertyValue(`--${name}`).trim()
    if (value) tokens[name] = value
  }
  return { nosvibebot: EMBED_VERSION, type: 'theme', scheme: 'dark', tokens }
}

/** What a frame of a tool's page may do: run its scripts and send its forms, in its own origin, and nothing more. */
export const SANDBOX = 'allow-scripts allow-forms allow-same-origin'

/** Features a page never gets, whatever it asks the webview for. */
export const DENIED_FEATURES = [
  'camera',
  'microphone',
  'geolocation',
  'display-capture',
  'clipboard-read',
  'clipboard-write',
  'fullscreen',
  'payment',
  'usb',
  'serial',
  'hid',
  'bluetooth',
  'midi',
  'screen-wake-lock',
]
  .map((feature) => `${feature} 'none'`)
  .join('; ')
