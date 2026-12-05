// The pages of the app. A page is an entry of `PAGES`: the sidebar lists them in that
// order and the window shows the one the route names. The shell knows nothing else about
// any of them. The tabs of a character's page are listed the same way, in
// features/character/tabs.tsx. What plugins show is not listed here: the page of Plugins
// and the page of a character show it, for the plugins that are on.

import type { ReactNode } from 'react'
import { CharacterPage } from '../features/character/Character.tsx'
import { Configs } from '../features/configs/Configs.tsx'
import { Macros } from '../features/macros/Macros.tsx'
import { Party } from '../features/party/Party.tsx'
import { type Character, isConnected, sourceOf } from '../features/party/party.ts'
import { SettingsPage } from '../features/settings/Settings.tsx'
import { PluginsPage, iconOf } from '../plugins/Plugins.tsx'
import { showing, uiOf } from '../plugins/uis.ts'
import type { OwnedConfig, PluginView, ToolView } from '../protocol.ts'
import type { ToolSaid } from '../tools/ToolFrames.tsx'
import { ToolsPage } from '../tools/ToolsPage.tsx'
import type { IconName } from '@nosvibebot/ui'

/** What a page is shown with. */
export interface PageContext {
  /** The route after the page's own part: `['layouts', '0.9.3.3261']` for `#settings/layouts/0.9.3.3261`. */
  path: string[]
  /** The game clients on this PC. */
  characters: Character[]
  /** The plugins compiled into NosVibeBOT, and what each is doing. */
  plugins: PluginView[]
  /** The tools of the tool API the player allowed. */
  tools: ToolView[]
  /** What the pages of tools said about themselves, by tool. */
  said: Record<string, ToolSaid>
  /** The player's macros, by name. */
  macros: OwnedConfig[]
}

/** A page under another in the sidebar: `#<page>/<key>`. */
export interface SubPage {
  key: string
  label: string
  icon: IconName
  /** A short mark next to its label: what the page of a tool asked for. */
  badge?: string
}

export interface Page {
  /** The first part of its routes. */
  key: string
  label: string
  icon: IconName
  /** The heading it stands under in the sidebar; pages with the same one are neighbours. */
  group?: string
  /** A number shown next to its label. */
  count?: (context: PageContext) => number
  /** The pages under it in the sidebar, if it has any right now. */
  children?: (context: PageContext) => SubPage[]
  render: (context: PageContext) => ReactNode
}

/** The pages, in the order of the sidebar. The first one is where the app opens. */
export const PAGES: Page[] = [
  {
    key: 'party',
    label: 'Party',
    icon: 'grid',
    count: ({ characters }) => characters.filter(isConnected).length,
    render: ({ path, characters, plugins }) =>
      path[0] ? (
        <CharacterPage character={characters.find((c) => c.client.id === path[0])} tab={path[1]} plugins={plugins} />
      ) : (
        <Party characters={characters} />
      ),
  },
  {
    key: 'configs',
    label: 'Configs',
    icon: 'file',
    group: 'Automation',
    render: ({ characters }) => <Configs source={characters[0] && sourceOf(characters[0])} />,
  },
  {
    key: 'macros',
    label: 'Macros',
    icon: 'code',
    group: 'Automation',
    count: ({ macros }) => macros.length,
    // A new one first, then each macro: the tree the player opens and closes.
    children: ({ macros }) => [
      { key: 'new', label: 'New macro', icon: 'plus' },
      ...macros.map((macro) => ({ key: macro.id, label: macro.name, icon: 'code' as const })),
    ],
    render: ({ path, characters }) => <Macros path={path} characters={characters} />,
  },
  {
    key: 'plugins',
    label: 'All plugins',
    icon: 'rows',
    group: 'Plugins',
    // The plugins that are on and have a page of their own.
    children: ({ plugins }) =>
      showing(plugins, 'page')
        .filter((plugin) => uiOf(plugin)?.page)
        .map(({ manifest }) => ({ key: manifest.id, label: manifest.name, icon: iconOf(manifest.category) })),
    render: ({ path, plugins }) => <PluginsPage path={path} plugins={plugins} />,
  },
  {
    key: 'tools',
    label: 'External tools',
    icon: 'monitor',
    group: 'Plugins',
    count: ({ tools }) => tools.length,
    // The tools that show a page right now. (The page itself is shown by the window, in ToolFrames.)
    children: ({ tools, said }) =>
      tools
        .filter((tool) => tool.page !== null)
        .map((tool) => ({ key: tool.id, label: tool.name, icon: 'code', badge: said[tool.id]?.badge })),
    render: ({ path, tools, said }) => <ToolsPage path={path} tools={tools} said={said} />,
  },
  {
    key: 'settings',
    label: 'Settings',
    icon: 'sliders',
    group: 'NosVibeBOT',
    render: ({ path, characters }) => <SettingsPage path={path} characters={characters} />,
  },
]

/** The page a route names, or the first one. */
export const pageOf = (route: string[]): Page => PAGES.find((page) => page.key === route[0]) ?? PAGES[0]!

/** The pages as the sidebar groups them: neighbours under the same heading. */
export function groupsOf(pages: Page[]): { heading?: string; pages: Page[] }[] {
  const groups: { heading?: string; pages: Page[] }[] = []
  for (const page of pages) {
    const last = groups.at(-1)
    if (last && last.heading === page.group) last.pages.push(page)
    else groups.push({ heading: page.group, pages: [page] })
  }
  return groups
}
