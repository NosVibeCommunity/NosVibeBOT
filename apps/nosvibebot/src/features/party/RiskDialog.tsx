import { useEffect, useRef } from 'react'
import { Icon } from '@nosvibebot/ui'
import { type Character, integrityNotice, nameOf } from './party.ts'

/** Asks the player whether to inject a client that is not the official game client, at their own risk. */
export function RiskDialog({ character, onConfirm, onClose }: { character: Character; onConfirm: () => void; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
  }, [])
  const notice = integrityNotice(character)

  return (
    <dialog
      ref={dialog}
      className="risk-dialog"
      aria-labelledby="risk-title"
      onClose={onClose}
      onClick={(e) => e.target === e.currentTarget && onClose()}
    >
      <header className="risk-head">
        <span className="risk-icon">
          <Icon name="shield" />
        </span>
        <div>
          <h2 id="risk-title">Inject at your own risk?</h2>
          <p className="muted">{nameOf(character)}</p>
        </div>
        <button className="icon-btn" onClick={onClose} aria-label="Close">
          <Icon name="x" />
        </button>
      </header>
      <p>{notice?.hint}</p>
      <p className="notice-line" data-tone="bad">
        If this is a private server, you may be banned the moment NosVibeBOT is injected.
      </p>
      <footer className="m-actions">
        <button type="button" className="btn btn-line" onClick={onClose} autoFocus>
          Cancel
        </button>
        <button
          type="button"
          className="btn btn-line btn-stop"
          onClick={() => {
            onConfirm()
            onClose()
          }}
        >
          Inject at my own risk
        </button>
      </footer>
    </dialog>
  )
}
