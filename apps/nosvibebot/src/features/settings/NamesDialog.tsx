import { useEffect, useRef, useState } from 'react'
import { Icon } from '@nosvibebot/ui'
import { Portrait } from '../party/Portrait.tsx'
import { type Character, isPlayable } from '../party/party.ts'

interface Props {
  characters: Character[]
  /** The names chosen so far, by character id. */
  chosen: Partial<Record<number, string>>
  /** Keeps the names; rejected (and the dialog stays) if NosVibeBOT cannot. */
  onSave: (chosen: Record<number, string>) => Promise<unknown>
  onClose: () => void
}

/** One line of the dialog: a character in a game client now, or one that has a name from before. */
interface Line {
  id: number
  character?: Character
}

/** Where the player gives the characters of their game clients names of their own choosing. */
export function NamesDialog({ characters, chosen, onSave, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
  }, [])
  const [names, setNames] = useState<Record<number, string>>(() => ({ ...(chosen as Record<number, string>) }))
  const [failure, setFailure] = useState<string>()
  const [saving, setSaving] = useState(false)

  const playing = characters.filter(isPlayable)
  const ids = new Set(playing.map((c) => c.client.game!.player.id))
  const lines: Line[] = [
    ...playing.map((character) => ({ id: character.client.game!.player.id, character })),
    // Characters not in a game client now keep their names, and can lose them here.
    ...Object.keys(chosen)
      .map(Number)
      .filter((id) => !ids.has(id))
      .map((id) => ({ id })),
  ]

  const save = () => {
    setSaving(true)
    onSave(names).then(
      () => setSaving(false),
      (e: Error) => {
        setSaving(false)
        setFailure(e.message)
      },
    )
  }

  return (
    <dialog
      ref={dialog}
      className="names-dialog"
      aria-labelledby="names-title"
      onClose={onClose}
      onClick={(e) => e.target === e.currentTarget && onClose()}
    >
      <header className="names-head">
        <div>
          <h2 id="names-title">Names of your characters</h2>
          <p className="muted">
            The game and NosVibeBOT show these while character names are hidden. A character left empty gets a made-up name.
          </p>
        </div>
        <button className="icon-btn" onClick={onClose} aria-label="Close">
          <Icon name="x" />
        </button>
      </header>

      {lines.length === 0 ? (
        <p className="names-empty muted">No character is in a game client now. Log in with one, and give it a name here.</p>
      ) : (
        <ul className="names-list">
          {lines.map(({ id, character }) => (
            <li key={id}>
              <span className="names-face">{character ? <Portrait character={character} /> : <span className="glyph">#</span>}</span>
              <span className="names-who">
                <b>{character ? character.client.game!.player.name : `Character #${id}`}</b>
                <small>{character ? `#${id} · shown under this name now` : 'not in a game client now'}</small>
              </span>
              <input
                className="field"
                value={names[id] ?? ''}
                placeholder="Made-up name"
                maxLength={24}
                spellCheck={false}
                aria-label={`Name for character #${id}`}
                onChange={(e) => setNames({ ...names, [id]: e.target.value.replace(/\s/g, '') })}
              />
            </li>
          ))}
        </ul>
      )}

      {failure && (
        <p className="notice-line" data-tone="bad">
          {failure}
        </p>
      )}
      <footer className="m-actions">
        <button type="button" className="btn btn-line" onClick={onClose}>
          Cancel
        </button>
        <button type="button" className="btn btn-go" onClick={save} disabled={saving}>
          Save names
        </button>
      </footer>
    </dialog>
  )
}
