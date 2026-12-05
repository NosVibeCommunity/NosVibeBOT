// What the plugin shows: here, a page of its own under Plugins in the sidebar. It hears
// what its Rust code (../src/lib.rs) tells it with `usePluginEvents`, and asks it things
// with `plugin.call`.

import { definePlugin, usePlugin, usePluginEvents } from '@nosvibebot/plugin-sdk'
import { Empty } from '@nosvibebot/ui'
import { useEffect, useState } from 'react'
import styles from './styles.module.css'

/** A character in the game, as ../src/lib.rs tells it. */
interface InGame {
  clientId: string
  name: string
  level: number
  map: string
}

function Page() {
  const plugin = usePlugin()
  const [characters, setCharacters] = useState<InGame[]>([])

  // Who is there when the page opens; then what the plugin tells, every second.
  useEffect(() => {
    void plugin.call<InGame[]>('characters').then(setCharacters)
  }, [plugin])
  usePluginEvents<InGame[]>({}, setCharacters)

  if (characters.length === 0) return <Empty title="Nobody is in the game">Start a game client and log in.</Empty>
  return (
    <ul className={styles.list}>
      {characters.map((character) => (
        <li key={character.clientId}>
          <b>{character.name}</b> level {character.level}, on {character.map}
        </li>
      ))}
    </ul>
  )
}

export default definePlugin({ page: Page })
