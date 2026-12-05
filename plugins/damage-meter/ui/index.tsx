// The page of the damage meter, under Plugins in the sidebar. It hears what ../src/lib.rs
// counts with `usePluginEvents`, and turns the meter on and off with `plugin.call`.

import { definePlugin } from '@nosvibebot/plugin-sdk'
import { DamageMeter } from './DamageMeter.tsx'

export default definePlugin({ page: DamageMeter })
