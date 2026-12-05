// SPDX-License-Identifier: MIT
// @nosvibebot/embed: what the page of a tool needs to sit well inside NosVibeBOT's window
// (docs/EMBEDDING.md). One file, no dependencies: serve it next to your page as it is.
//
//   import { connect } from './embed.js'
//   const nosvibebot = connect()
//   nosvibebot.setTitle('Farming at Mount Krem')
//   nosvibebot.toast('Done', 'good')
//
// The window sends the page its theme (applied as CSS variables, `--np-accent` and so
// on) and whether it is seen; the page can set a title and a badge, show a toast and go
// to a page of the window. That is all: NosVibeBOT gives a page no data and no way to call
// it. What your page shows of the game, your own program fetches over the tool API.

/** The version of the messages; every message carries it as `nosvibebot`. */
export const VERSION = 1

/** The origins NosVibeBOT's window has: a release build, and a debug build's dev server. */
const HOST = /^https?:\/\/(tauri\.)?localhost(:\d+)?$/

/**
 * Connects the page to the window it is shown in. Outside NosVibeBOT (opened in a browser,
 * or in a window of its own) it connects to nothing, and every call does nothing.
 *
 * @param {{ window?: Window, applyTheme?: boolean }} [options] `applyTheme: false` leaves
 *   the theme to `onTheme`; `window` is for tests.
 * @returns {import('./embed').Host}
 */
export function connect(options = {}) {
  const view = options.window ?? window
  const applyTheme = options.applyTheme ?? true
  const embedded = view.parent !== view
  /** @type {string | undefined} */
  let host
  /** @type {Set<(theme: import('./embed').Theme) => void>} */
  const themeListeners = new Set()
  /** @type {Set<(visible: boolean) => void>} */
  const visibilityListeners = new Set()
  let visible = true
  /** @type {import('./embed').Theme | undefined} */
  let theme

  /**
   * What the page said before the window answered, sent once it does: the last title and
   * badge, and the first few toasts. A route is not kept: the page was not seen then.
   * @type {{ title?: Record<string, unknown>, badge?: Record<string, unknown>, toasts: Record<string, unknown>[] }}
   */
  let early = { toasts: [] }

  /** @param {Record<string, unknown>} message */
  const send = (message) => {
    if (!embedded) return
    // Before the window answered, only `ready` goes out, and it says nothing.
    if (!host && message.type !== 'ready') {
      if (message.type === 'title') early.title = message
      else if (message.type === 'badge') early.badge = message
      else if (message.type === 'toast' && early.toasts.length < 3) early.toasts.push(message)
      return
    }
    view.parent.postMessage({ nosvibebot: VERSION, ...message }, host ?? '*')
  }

  /** @param {MessageEvent} e */
  const listen = (e) => {
    if (!embedded || e.source !== view.parent || !HOST.test(e.origin)) return
    const data = e.data
    if (typeof data !== 'object' || data === null || data.nosvibebot !== VERSION) return
    if (!host) {
      host = e.origin
      const said = early
      early = { toasts: [] }
      for (const message of [said.title, said.badge, ...said.toasts]) if (message) send(message)
    }
    if (data.type === 'theme' && typeof data.tokens === 'object' && data.tokens !== null) {
      theme = { scheme: data.scheme === 'light' ? 'light' : 'dark', tokens: { ...data.tokens } }
      if (applyTheme) apply(view.document, theme)
      for (const listener of themeListeners) listener(theme)
    } else if (data.type === 'visibility' && typeof data.visible === 'boolean') {
      visible = data.visible
      for (const listener of visibilityListeners) listener(visible)
    }
  }
  view.addEventListener('message', listen)
  send({ type: 'ready' })

  return {
    embedded,
    get visible() {
      return visible
    },
    get theme() {
      return theme
    },
    setTitle: (title) => send({ type: 'title', title: title ?? null }),
    setBadge: (badge) => send({ type: 'badge', badge: badge ?? null }),
    toast: (text, tone = 'info') => send({ type: 'toast', text, tone }),
    navigate: (route) => send({ type: 'navigate', route: Array.isArray(route) ? route : [route] }),
    onTheme(listener) {
      themeListeners.add(listener)
      if (theme) listener(theme)
      return () => themeListeners.delete(listener)
    },
    onVisibility(listener) {
      visibilityListeners.add(listener)
      return () => visibilityListeners.delete(listener)
    },
    close() {
      view.removeEventListener('message', listen)
      themeListeners.clear()
      visibilityListeners.clear()
    },
  }
}

/**
 * Puts a theme on a page: each token as `--np-<name>` on the root element, and the
 * colour scheme, so that form controls and scroll bars match.
 *
 * @param {Document} document
 * @param {import('./embed').Theme} theme
 */
export function apply(document, theme) {
  const root = document.documentElement
  for (const [name, value] of Object.entries(theme.tokens)) {
    if (/^[a-z][a-z-]*$/.test(name) && typeof value === 'string') root.style.setProperty(`--np-${name}`, value)
  }
  root.style.colorScheme = theme.scheme
}
