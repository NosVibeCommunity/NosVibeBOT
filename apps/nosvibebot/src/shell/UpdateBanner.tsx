import { useState } from 'react'
import { Icon } from '@nosvibebot/ui'
import { commands } from '../bridge/commands.ts'
import { useLibrary } from '../features/configs/library.ts'
import { useUpdates } from '../shared/updates.ts'

/**
 * In the foot of the sidebar: a downloaded update, with the restart that installs it; or,
 * right after an update, that game clients injected before still run the older DLL.
 */
export function UpdateBanner() {
  const updates = useUpdates()
  const library = useLibrary()
  const [dismissed, setDismissed] = useState(false)
  const [failure, setFailure] = useState<string>()
  const state = updates?.state

  if (state?.state === 'ready') {
    return (
      <div className="update-banner" role="status">
        <span className="update-mark">
          <Icon name="star" />
        </span>
        <span className="label">
          <b>Version {state.version} is ready</b>
          {failure && <small data-tone="bad">{failure}</small>}
        </span>
        <button
          type="button"
          className="btn btn-go"
          title={state.downgrade ? 'Restart to switch' : 'Restart to update'}
          onClick={() => {
            setFailure(undefined)
            // The restart ends NosVibeBOT at once: edits still waiting to be saved go first.
            library
              .flush()
              .catch(() => undefined)
              .then(() => commands.applyUpdate())
              .catch((e: Error) => setFailure(e.message))
          }}
        >
          <Icon name="play" />
          <span>{state.downgrade ? 'Restart to switch' : 'Restart to update'}</span>
        </button>
      </div>
    )
  }

  if (updates?.updatedFrom && !dismissed) {
    return (
      <div className="update-banner" role="status" data-done>
        <span className="update-mark">
          <Icon name="check" />
        </span>
        <span className="label">
          <b>Updated to {updates.version}</b>
          <small>Restart your game clients to use the new version in them.</small>
        </span>
        <button type="button" className="icon-btn" onClick={() => setDismissed(true)} aria-label="Dismiss" title="Dismiss">
          <Icon name="x" />
        </button>
      </div>
    )
  }

  return null
}
