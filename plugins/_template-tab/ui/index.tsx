// What the plugin shows: here, a tab of every character's page. It talks to its own Rust
// code (../src/lib.rs) with `plugin.call`.

import { type CharacterProps, definePlugin, usePlugin } from '@nosvibebot/plugin-sdk'
import { Button, Notice } from '@nosvibebot/ui'
import { useState } from 'react'
import styles from './styles.module.css'

/** What `greet` of ../src/lib.rs answers. */
interface Greeting {
  text: string
  greetings: number
}

function Tab({ client }: CharacterProps) {
  const plugin = usePlugin()
  const [greeting, setGreeting] = useState<Greeting>()
  const [error, setError] = useState<string>()

  const greet = () =>
    plugin.call<Greeting>('greet', undefined, client).then(
      (answer) => {
        setGreeting(answer)
        setError(undefined)
      },
      (e: Error) => setError(e.message),
    )

  return (
    <div className={styles.tab}>
      <Button tone="go" onClick={greet}>
        Greet {client.game?.player.name}
      </Button>
      {greeting && (
        <p>
          {greeting.text} Greeted {greeting.greetings} times so far.
        </p>
      )}
      {error && <Notice tone="bad">{error}</Notice>}
    </div>
  )
}

export default definePlugin({ characterTab: { Tab } })
