import type { CharacterTab } from '../features/character/tabs.tsx'
import type { PluginView } from '../protocol.ts'
import { PluginSlot } from './PluginSlot.tsx'
import { showing, uiOf } from './uis.ts'

/** The tabs plugins add to a character's page, after its own: one per plugin that is on and has one. */
export function pluginTabs(plugins: PluginView[]): CharacterTab[] {
  return showing(plugins, 'characterTab').flatMap((plugin): CharacterTab[] => {
    const tab = uiOf(plugin)?.characterTab
    if (!tab) return []
    const { Tab, Mark } = tab
    return [
      {
        // No tab of the page itself has a dot in its key.
        key: `plugin.${plugin.manifest.id}`,
        label: plugin.manifest.name,
        // A plugin runs for a character in the game: before there is one, it has nothing to show.
        needs: 'character',
        mark:
          Mark &&
          ((character) => (
            <PluginSlot plugin={plugin} quiet>
              <Mark client={character.client} />
            </PluginSlot>
          )),
        render: ({ character }) => (
          <PluginSlot plugin={plugin}>
            <Tab client={character.client} />
          </PluginSlot>
        ),
      },
    ]
  })
}
