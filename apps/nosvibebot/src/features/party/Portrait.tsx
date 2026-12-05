import { useGameImage } from '../../shared/gameImage.ts'
import { type Character, nameOf, sourceOf } from './party.ts'

/**
 * The character's in-game portrait, read from the game's own files. Falls back to the
 * initial of its name while the portrait is unknown (no character in the game yet).
 */
export function Portrait({ character }: { character: Character }) {
  const icon = character.client.game?.player.portraitIcon
  const url = useGameImage(sourceOf(character), icon === undefined ? undefined : { kind: 'icon', id: icon })

  if (url) return <img className="avatar" src={url} alt="" crossOrigin="anonymous" />
  return <span className="glyph">{nameOf(character).charAt(0).toUpperCase()}</span>
}
