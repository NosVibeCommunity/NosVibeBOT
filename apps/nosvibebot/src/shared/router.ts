// Where in the app the window is: the URL hash, as the parts of a route.
// `#layouts/0.9.3.3261` is `['layouts', '0.9.3.3261']`.

import { useSyncExternalStore } from 'react'

export const hrefOf = (route: string[]) => `#${route.map(encodeURIComponent).join('/')}`

/** The route a hash names. A part that is not what `encodeURIComponent` gives is taken as it is written. */
export function parseRoute(hash: string): string[] {
  return hash
    .replace(/^#/, '')
    .split('/')
    .filter(Boolean)
    .map((part) => {
      try {
        return decodeURIComponent(part)
      } catch {
        return part
      }
    })
}

/** Goes to a route; Back returns from it. */
export function openRoute(route: string[]) {
  window.location.hash = hrefOf(route)
}

/** Goes to a route in place of the current one: Back skips what was shown. */
export function replaceRoute(route: string[]) {
  window.location.replace(hrefOf(route))
}

function subscribe(listener: () => void) {
  window.addEventListener('hashchange', listener)
  return () => window.removeEventListener('hashchange', listener)
}

/** The route the window is at, kept up to date. */
export function useRoute(): string[] {
  // The hash itself is what React compares: a route made anew each time would never be the same.
  const hash = useSyncExternalStore(subscribe, () => window.location.hash)
  return parseRoute(hash)
}
