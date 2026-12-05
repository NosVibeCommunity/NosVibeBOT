# Damage meter

A page under Plugins that counts the damage of every character on the map, as one game
client sees it: the server tells everyone on a map about every hit there.

- **Seen by** picks the game client the meter counts through; each has a meter of its own.
- **Start** and **Stop** turn that meter on and off. Only while it is on are the client's
  packets captured. **Reset** forgets what it counted.
- The table has, per character: the damage it dealt (its pets' and partner's included, and
  shown apart), its share, damage per second over the time the meter counted, its own hits
  that landed (missed ones on hover), how many of those were critical, its largest hit, the
  monsters it dealt the last hit to, and how often it died. A click on a heading sorts by
  that column; a second click turns the order round.
- Each character has the portrait the game shows for it (as itself, in its specialist, or as
  the monster it looks like): `portraitIcon` of the map's players, which the page asks for
  as a picture (`portrait`, through `host.image`). Until it is known, a dot of its class
  colour stands there.

## How it counts

`src/meter.rs` reads the packets as the server builds them (see the server emulator Morkhan,
`WingsAPI.Packets/ServerPackets/Battle`):

| Packet | What it counts |
|---|---|
| `su <caster> <target> … <alive> <hp %> <damage> <hit mode> …` | a hit: hit modes 0 and 5 land, 3 and 6 land critically, 1, 4 and 7 miss, the others (buffs, out of range) mean no damage. A hit that leaves a monster dead is a kill, one that leaves a character dead a death |
| `die <type> <id> …` | a death |
| `revive 1 <id> …` | a character lives again |
| `in 1 <name> - <id> …` | the name of a character |
| `in 2 <vnum> <id> … <owner type> <owner id> …` | whose pet or partner an NPC is |
| `in 3 <vnum> <id> …` | a monster (re)appears, so its next death is a kill again |

Who is already on the map when the meter starts is read from the map (`character.entities()`),
and again, at most every two seconds, when a hit comes from somebody it does not know.
Damage that names no caster (`dm`, as of a poison) is nobody's and is not counted.

The counts are kept for as long as the plugin is on; turning it off forgets them.
