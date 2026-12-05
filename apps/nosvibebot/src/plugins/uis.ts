// The UIs of the plugins compiled into NosVibeBOT: what `ui/index.tsx` of each folder of
// plugins/ exports. Which plugins there are, and which are on, is the runtime's to say
// (usePlugins.ts); this is only what each of them shows, and so where.

import type { Place, PluginUi } from '@nosvibebot/plugin-sdk'
import type { PluginView } from '../protocol.ts'

// The templates are what a new plugin is copied from: they are checked like plugins, and not shown.
const modules = import.meta.glob<{ default: PluginUi }>(['../../../../plugins/*/ui/index.tsx', '!../../../../plugins/_template-*/**'], {
  eager: true,
})

const UIS = new Map(Object.entries(modules).map(([path, module]) => [/\/plugins\/([^/]+)\/ui\//.exec(path)![1]!, module.default]))

/** What a plugin shows, if it shows anything. */
export const uiOf = (plugin: PluginView): PluginUi | undefined => UIS.get(plugin.manifest.id)

/** The plugins that are on and show something in a place, in the order of the sidebar: by category, then by name. */
export function showing(plugins: PluginView[], place: Place): PluginView[] {
  return plugins
    .filter((plugin) => plugin.enabled && uiOf(plugin)?.[place])
    .sort((a, b) => a.manifest.category.localeCompare(b.manifest.category) || a.manifest.name.localeCompare(b.manifest.name))
}
