// Whether the game has an image is only known once it was asked for: the game has a face
// for many monsters, not for all. What was found is remembered for the lifetime of the
// page: the same icon is the same image whichever client it was read for. What was not
// found is remembered for where it was looked for: another installation may have it, and
// so may the same one once NosVibeBOT knows where it is.

import { useEffect, useSyncExternalStore } from 'react'
import { imageUrl } from '../bridge/images.ts'
import type { ImageRef } from '../protocol.ts'

/** The address of each image that was found. */
const found = new Map<string, string>()
/** The addresses that were asked and had no image, and those that are being asked. */
const missing = new Set<string>()
const loading = new Set<string>()
/** Which game the images are of, counted from the first: another folder has other images under the same ids. */
let game = 0
const listeners = new Set<() => void>()

const keyOf = (image: ImageRef) => `${image.kind}:${image.id}`

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

function load(clientId: string | undefined, image: ImageRef) {
  const key = keyOf(image)
  // Asked anew of another game: neither what is kept here nor what the browser keeps is of it.
  const url = `${imageUrl(clientId, image)}?game=${game}`
  const asked = game
  if (found.has(key) || missing.has(url) || loading.has(url)) return
  loading.add(url)
  const probe = new Image()
  // As everything that shows it asks for it: a mask and a canvas need it asked for like this.
  probe.crossOrigin = 'anonymous'
  probe.onload = () => {
    loading.delete(url)
    if (asked !== game) return
    if (!found.has(key)) found.set(key, url)
    for (const listener of listeners) listener()
  }
  probe.onerror = () => {
    loading.delete(url)
    missing.add(url)
  }
  probe.src = url
}

/** A game may be there that was not before: what was not found is asked for again. */
export function forgetMissingImages() {
  missing.clear()
}

/** The game's files are somewhere else now: every image is asked for again. */
export function forgetImages() {
  game += 1
  found.clear()
  missing.clear()
  for (const listener of listeners) listener()
}

/**
 * The address of an image of the game, read from the game files of the installation the
 * client of `source` runs from (or of whichever game NosVibeBOT finds, without one).
 * `undefined` while it is not known, which includes "the game has no such image".
 */
export function useGameImage(source: { clientId: string } | undefined, image: ImageRef | undefined): string | undefined {
  const key = image && keyOf(image)
  const url = useSyncExternalStore(subscribe, () => (key ? found.get(key) : undefined))
  const of = useSyncExternalStore(subscribe, () => game)
  // An empty id is how a page says "no client in particular".
  const clientId = source?.clientId || undefined
  useEffect(() => {
    if (image) load(clientId, image)
    // `key` says everything `image` does.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, clientId, of])
  return url
}
