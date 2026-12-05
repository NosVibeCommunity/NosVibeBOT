/** What a tool that asks for a permission of docs/TOOL_API.md may do, in the player's words. */
const PERMISSIONS: Record<string, string> = {
  'game.read': 'Reads your characters, their bags and skills, and what stands on their maps',
  'game.act': 'Plays your characters: walks, fights, uses items and skills',
  'packets.read': 'Sees everything the game and its server say to each other, your chat and whispers among it',
  'packets.send': 'Says anything to the server in the name of your characters, and tells the game anything as if the server said it',
  'packets.block': 'Chooses which packets of your characters the game drops',
  login: 'Sees the characters of your account, chooses servers and characters, and logs out',
  'bot.read': 'Sees what the bot does and which configs your characters play',
  'bot.control': 'Starts and stops the bot',
  'clients.inject': 'Connects NosVibeBOT to game clients',
  'ui.embed': 'Shows a page of its own in this window, under External tools. The page is the program\u2019s, not NosVibeBOT\u2019s',
}

/** The file of a path, without the folders before it. */
export const fileOf = (path: string) => path.slice(Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/')) + 1)

/** What a tool may do, or wants to: each permission with what it means. */
export function ToolPermissions({ permissions }: { permissions: string[] }) {
  return (
    <ul className="plugin-permissions" aria-label="What it may do">
      <li>
        <code>clients</code>
        Sees which game clients run, and whether NosVibeBOT is connected to them
      </li>
      {permissions.map((permission) => (
        <li key={permission}>
          <code>{permission}</code>
          {/* A permission this window does not know is one it cannot vouch for. */}
          {PERMISSIONS[permission] ?? 'Something this NosVibeBOT cannot describe'}
        </li>
      ))}
    </ul>
  )
}
