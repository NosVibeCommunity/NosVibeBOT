import { type Character, isConnected } from '../party/party.ts'
import { useEntities } from './entities.ts'
import { MiniMap } from './MiniMap.tsx'

interface Props {
  character: Character
}

/** Where the character stands: a live map of its surroundings, and nothing more. */
export function OverviewTab({ character }: Props) {
  const game = character.client.game

  // The map is only watched while somebody looks at it.
  const entities = useEntities(character)

  if (!game || !isConnected(character)) {
    return (
      <div className="empty">
        <b>{isConnected(character) ? 'No character in the game' : 'Not injected'}</b>
        <p>
          {isConnected(character)
            ? 'The map shows up once a character enters the game.'
            : 'Inject NosVibeBOT into this game client to see where the character stands.'}
        </p>
      </div>
    )
  }

  return (
    <div className="overview">
      <MiniMap
        character={character}
        map={game.map}
        selfId={game.player.id}
        entities={entities}
        caption={`Position ${game.player.position.x}, ${game.player.position.y}`}
      />
    </div>
  )
}
