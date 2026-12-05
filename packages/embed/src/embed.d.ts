// SPDX-License-Identifier: MIT
// The types of embed.js.

/** The version of the messages. */
export declare const VERSION: 1

/** The look of NosVibeBOT's window: its design tokens by name (`accent`, `text`, `radius-md`…). */
export interface Theme {
  scheme: 'dark' | 'light'
  tokens: Record<string, string>
}

export type Tone = 'info' | 'good' | 'bad'

/** The window a page is shown in. */
export interface Host {
  /** Whether the page is inside NosVibeBOT's window at all. Outside it, every call does nothing. */
  readonly embedded: boolean
  /** Whether the page is seen right now: NosVibeBOT keeps it loaded while another page is shown. */
  readonly visible: boolean
  /** The theme, once the window sent it. */
  readonly theme: Theme | undefined
  /** What the page shows right now, next to the tool's name: one line, 80 characters at most; null for nothing. */
  setTitle(title: string | null): void
  /** A short mark next to the tool's name in the sidebar (a count, say): 8 characters or 0–9999; null for none. */
  setBadge(badge: string | number | null): void
  /** A line the window shows for a moment, under the tool's name: 200 characters at most. */
  toast(text: string, tone?: Tone): void
  /** Goes to a page of the window, by its route: `'party'`, or `['party', clientId]`. Only while the page is seen. */
  navigate(route: string | string[]): void
  /** Called with the theme when it comes, and at once if it came already. Returns what stops it. */
  onTheme(listener: (theme: Theme) => void): () => void
  /** Called when the page is shown or hidden. Returns what stops it. */
  onVisibility(listener: (visible: boolean) => void): () => void
  /** Stops listening to the window. */
  close(): void
}

export declare function connect(options?: { window?: Window; applyTheme?: boolean }): Host

/** Puts a theme on a page: each token as `--np-<name>`, and the colour scheme. */
export declare function apply(document: Document, theme: Theme): void
