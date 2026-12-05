import { useGameImage } from './gameImage.ts'

/** The NosVibeBOT and game client whose game files an icon is read from. */
interface Source {
  clientId: string
}

interface Props {
  source: Source | undefined
  /** Id in the game's icon archive. */
  id: number
}

/** An item or skill icon from the game's own files; an empty box until it has arrived. */
export function GameIcon({ source, id }: Props) {
  const url = useGameImage(source, id > 0 ? { kind: 'icon', id } : undefined)
  return url ? <img className="gicon" src={url} alt="" crossOrigin="anonymous" /> : <span className="gicon" />
}

/**
 * Where the faces of the monsters start in the game's icon archive. A monster's face is
 * this plus its look, which its variants share; the game reports it as `icon`. Monsters
 * saved before that was known have only their vnum, which is the look of many of them.
 */
const MONSTER_ICONS = 8000

interface MonsterIconProps {
  source: Source | undefined
  vnum: number
  /** Its face as the game picks it, when that is known; otherwise the vnum stands in for the look. */
  icon?: number
  /** Its first letter stands in for a monster the game has no face for. */
  name: string
}

/** The face the game shows for a kind of monster. The game has one for many monsters, not for all. */
export function MonsterIcon({ source, vnum, icon, name }: MonsterIconProps) {
  const url = useGameImage(source, { kind: 'icon', id: icon || MONSTER_ICONS + vnum })
  return url ? (
    <img className="gicon" src={url} alt="" crossOrigin="anonymous" />
  ) : (
    <span className="gicon gicon-letter">{name.trim().charAt(0).toUpperCase() || '?'}</span>
  )
}
