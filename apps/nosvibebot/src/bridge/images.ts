// Images from the game's data files (icons, map layouts). The app serves them as PNG files
// under a scheme of its own (apps/nosvibebot/src-tauri/src/images.rs), read from the game
// installed next to a client.

import type { ImageRef } from '../protocol.ts'

/**
 * The address of an image of the game, for an `<img>`. It is read from the game files of
 * the installation `clientId` runs from; without one, from whichever game NosVibeBOT finds.
 */
export function imageUrl(clientId: string | undefined, image: ImageRef): string {
  // How WebView2 spells `gameimage://localhost/...`.
  return `http://gameimage.localhost/${encodeURIComponent(clientId || '-')}/${image.kind}/${image.id}`
}
