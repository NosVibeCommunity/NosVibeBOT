// What the plugin shows: here, only a settings panel, with the plugin on the Plugins page.
// It asks its Rust code (../src/lib.rs) for what is set, and saves it, with `plugin.call`.

import { definePlugin, usePlugin } from '@nosvibebot/plugin-sdk'
import { Button, Field, Notice } from '@nosvibebot/ui'
import { useEffect, useState } from 'react'
import styles from './styles.module.css'

/** What `settings` of ../src/lib.rs answers, and `save` takes. */
interface Settings {
  low_hp: number
}

function SettingsPanel() {
  const plugin = usePlugin()
  const [settings, setSettings] = useState<Settings>()
  const [said, setSaid] = useState<{ tone: 'ok' | 'bad'; text: string }>()

  useEffect(() => {
    void plugin.call<Settings>('settings').then(setSettings)
  }, [plugin])

  if (!settings) return null
  const save = () =>
    plugin.call('save', settings).then(
      () => setSaid({ tone: 'ok', text: 'Saved.' }),
      (e: Error) => setSaid({ tone: 'bad', text: e.message }),
    )

  return (
    <div className={styles.panel}>
      <label>
        Warn below
        <Field type="number" min={1} max={100} value={settings.low_hp} onChange={(e) => setSettings({ low_hp: Number(e.target.value) })} />%
        HP
      </label>
      <Button onClick={save}>Save</Button>
      {said && <Notice tone={said.tone}>{said.text}</Notice>}
    </div>
  )
}

export default definePlugin({ settings: SettingsPanel })
