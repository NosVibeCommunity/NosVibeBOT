// The player's collection of configs and sets. It lives in files in NosVibeBOT's data
// folder, which the runtime reads and writes; this keeps a copy for the page, changes it at
// once when something is edited and tells the runtime a moment later. The runtime says
// when the collection changed, whoever changed it (a tool can), and it is read again then.

import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import { commands } from '../../bridge/commands.ts'
import { useSubscription } from '../../shared/useSubscription.ts'
import { emptyMacro } from '../macros/model.ts'
import {
  CONFIG_FORMAT,
  type Config,
  type ConfigBody,
  type ConfigKind,
  type ConfigSet,
  type Loadout,
  type OwnedConfig,
} from '../../protocol.ts'

/** How long edits of a config are gathered before they are sent. */
const SAVE_DELAY_MS = 400

export const CONFIG_KINDS: ConfigKind[] = ['combat', 'skills', 'items', 'route', 'drops', 'packets', 'macro']

export const KIND_LABEL: Record<ConfigKind, string> = {
  combat: 'Combat',
  skills: 'Skills',
  items: 'Items',
  route: 'Route',
  drops: 'Drop',
  packets: 'Packets',
  macro: 'Macro',
}

/** A config of a kind that says nothing yet. A route is the route of one map. */
export function emptyBody(kind: ConfigKind, map?: { id: number; name: string }): ConfigBody {
  switch (kind) {
    case 'combat':
      return {
        kind,
        config: {
          filter: 'blacklist',
          monsters: [],
          priority: [],
          radius: 10,
          selectTarget: true,
          attackWithCompanions: false,
          ignoreBosses: false,
        },
      }
    case 'skills':
      return { kind, config: { rules: [] } }
    case 'items':
      return { kind, config: { rules: [] } }
    case 'drops':
      return { kind, config: { filter: 'blacklist', items: [], radius: 8, others: false, duringFight: false } }
    case 'packets':
      return { kind, config: { blocked: [] } }
    case 'macro':
      return { kind, config: emptyMacro() }
    case 'route':
      return {
        kind,
        config: {
          mapId: map?.id ?? 0,
          mapName: map?.name || undefined,
          points: [],
          repeat: true,
          walkWithCompanions: false,
          randomize: 0,
          waitForMonsters: false,
          waitAtPointMs: 0,
          waitAtEndMs: 0,
          returnAmulet: false,
        },
      }
  }
}

/** A config without what only the collection knows about it: what the runtime keeps, and what a file holds. */
export function plain(config: Config): Config {
  const { nosvibebot, id, name, description, kind, config: content } = config
  // An empty description is left out, as the runtime leaves it out.
  return { nosvibebot, id, name, ...(description ? { description } : {}), kind, config: content } as Config
}

/** Whether two configs say the same under the same name. */
export const sameConfig = (a: Config, b: Config) => JSON.stringify(sorted(plain(a))) === JSON.stringify(sorted(plain(b)))

/** A value with the keys of its objects in order, so that equal values look equal as text. */
function sorted(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sorted)
  if (value === null || typeof value !== 'object') return value
  const entries = Object.entries(value).sort(([a], [b]) => (a < b ? -1 : 1))
  return Object.fromEntries(entries.map(([key, inner]) => [key, sorted(inner)]))
}

/** The ids of every config a loadout names. */
export const idsOf = (loadout: Loadout) =>
  [loadout.combat, loadout.skills, loadout.items, loadout.drops, loadout.packets, ...loadout.routes, ...(loadout.macros ?? [])].filter(
    (id): id is string => id !== undefined,
  )

/**
 * The collection as it is read again, with what was edited here since kept as it is here:
 * `mine` are the configs with edits the runtime has not taken yet.
 */
export function merged(local: OwnedConfig[] | undefined, read: OwnedConfig[], mine: (id: string) => boolean): OwnedConfig[] {
  const kept = (local ?? []).filter((config) => mine(config.id))
  const keptIds = new Set(kept.map((config) => config.id))
  return [...read.filter((config) => !keptIds.has(config.id)), ...kept]
}

/**
 * Which configs have edits the runtime has not taken: from an edit until the runtime
 * answers the save of that very edit. A save that was sent before a later edit does not
 * settle it, and neither does one that failed.
 */
export class Pending {
  private edited = new Map<string, number>()
  private taken = new Map<string, number>()

  /** Notes an edit of a config. Answers which edit of it this is, for `took`. */
  edit(id: string): number {
    const edit = (this.edited.get(id) ?? 0) + 1
    this.edited.set(id, edit)
    return edit
  }

  /** The edit of a config that would be sent now. */
  last(id: string): number {
    return this.edited.get(id) ?? 0
  }

  /** The runtime took a config as it was after that edit. */
  took(id: string, edit: number) {
    if (edit > (this.taken.get(id) ?? 0)) this.taken.set(id, edit)
  }

  has(id: string): boolean {
    return this.last(id) > (this.taken.get(id) ?? 0)
  }

  /** The config is gone. */
  forget(id: string) {
    this.edited.delete(id)
    this.taken.delete(id)
  }

  all(): Set<string> {
    return new Set([...this.edited.keys()].filter((id) => this.has(id)))
  }
}

export interface Library {
  /** Absent until the collection has been read. */
  configs?: OwnedConfig[]
  sets?: ConfigSet[]
  /** Why the last thing asked of NosVibeBOT did not work. */
  error?: string
  find: (id: string | undefined) => OwnedConfig | undefined
  /** Adds a config. With `id`, one that is to have that id; if the collection has it, it is returned as it is. */
  create: (name: string, body: ConfigBody, extra?: { id?: string; description?: string }) => Promise<OwnedConfig | undefined>
  /** Changes what a config says. Everything that plays it follows. */
  change: (id: string, apply: (body: ConfigBody) => ConfigBody) => void
  rename: (id: string, name: string) => void
  describe: (id: string, description: string) => void
  remove: (id: string) => void
  createSet: (name: string, loadout: Loadout) => Promise<ConfigSet | undefined>
  changeSet: (id: string, change: { name?: string; loadout?: Loadout }) => void
  removeSet: (id: string) => void
  /**
   * Has the runtime take every edit made so far. Whatever names a config by its id (a
   * bot that is started, a macro that is run) waits for this first: the runtime plays
   * what it holds. Fails if the runtime did not take one of `needed` (the ids of the
   * configs that are about to be played; any config, without them): what would play is
   * not what is shown.
   */
  flush: (needed?: string[]) => Promise<void>
}

const NOT_READY = () => {
  throw new Error('the collection is used outside of the app')
}

export const LibraryContext = createContext<Library>({
  find: () => undefined,
  create: NOT_READY,
  change: NOT_READY,
  rename: NOT_READY,
  describe: NOT_READY,
  remove: NOT_READY,
  createSet: NOT_READY,
  changeSet: NOT_READY,
  removeSet: NOT_READY,
  flush: NOT_READY,
})

export const useLibrary = () => useContext(LibraryContext)

/**
 * Reads the collection and keeps it. The runtime is told about changed and deleted configs:
 * it writes their files, and has whatever plays them follow.
 */
export function useLibraryStore(): Library {
  const [configs, setConfigs] = useState<OwnedConfig[]>()
  const [sets, setSets] = useState<ConfigSet[]>()
  const [error, setError] = useState<string>()

  const latest = useRef({ configs, sets })
  latest.current = { configs, sets }
  /** Configs whose content was edited and not sent yet, and the timer that sends them. */
  const unsaved = useRef(new Map<string, ReturnType<typeof setTimeout>>())
  /** What was sent and not answered yet. Requests are taken in the order they were sent. */
  const sending = useRef(new Set<Promise<unknown>>())
  /** The configs with edits the runtime has not taken: reading the collection leaves them as they are here. */
  const pending = useRef(new Pending())
  /** Why the runtime did not take a config, by its id, until it takes it. */
  const refused = useRef(new Map<string, string>())
  /** How many times the collection was asked for, and which of the answers was the last to be kept. */
  const reads = useRef({ asked: 0, kept: 0 })

  /** What changes the collection, one request at a time: the runtime takes the changes in the order they were made. */
  const turn = useRef<Promise<unknown>>(Promise.resolve())
  /** How many such requests were made so far. */
  const changes = useRef(0)
  const inOrder = useCallback(<T>(request: () => Promise<T>): Promise<T> => {
    changes.current += 1
    const sent = turn.current.then(request)
    turn.current = sent.catch(() => undefined)
    return sent
  }, [])

  /** Keeps a request among those `flush` waits for until it is answered. */
  const track = useCallback(<T>(sent: Promise<T>): Promise<T> => {
    sending.current.add(sent)
    const done = () => void sending.current.delete(sent)
    sent.then(done, done)
    return sent
  }, [])

  /** Runs a request; a failure is shown, and gives `undefined`. */
  const attempt = useCallback(
    <T>(request: () => Promise<T>): Promise<T | undefined> =>
      track(
        request().then(
          (result) => {
            // A config the runtime refused stays said until it takes it.
            setError(refused.current.values().next().value)
            return result
          },
          (e: unknown) => {
            setError((e as Error).message)
            return undefined
          },
        ),
      ),
    [track],
  )

  const load = useCallback(async () => {
    const read = ++reads.current.asked
    // A save that is on its way may be answered before or after this is: either way the
    // config is here as it was sent.
    const before = pending.current.all()
    const changed = changes.current
    // Read when everything that was sent before is answered: what it says is not older than that.
    const result = await attempt(() => turn.current.then(() => commands.library()))
    // An answer that was overtaken by a later one says nothing new.
    if (!result || read < reads.current.kept) return
    // Something was changed here while it was read (a set, a config that was deleted):
    // it may say how things were before that. It is read again, after that change.
    if (changes.current !== changed) return void load()
    reads.current.kept = read
    const mine = (id: string) => before.has(id) || pending.current.has(id)
    setConfigs((local) => merged(local, result.configs, mine))
    setSets(result.sets)
  }, [attempt])
  // Told when the subscription starts, and whenever someone changed the collection. If it
  // was this page, what comes back is what it has.
  useSubscription({ topic: 'library' }, () => void load())

  const put = useCallback((config: OwnedConfig) => setConfigs((all) => all && [...all.filter((c) => c.id !== config.id), config]), [])

  const save = useCallback(
    (id: string) => {
      unsaved.current.delete(id)
      const config = latest.current.configs?.find((c) => c.id === id)
      if (!config) return
      const edit = pending.current.last(id)
      const sent = plain(config)
      void track(
        inOrder(() => commands.putConfigs([sent])).then(
          () => {
            pending.current.took(id, edit)
            refused.current.delete(id)
            setError(refused.current.values().next().value)
          },
          (e: unknown) => {
            refused.current.set(id, (e as Error).message)
            setError((e as Error).message)
          },
        ),
      )
    },
    [track, inOrder],
  )
  /** Sends a config a moment after its last edit. */
  const saveSoon = useCallback(
    (id: string) => {
      clearTimeout(unsaved.current.get(id))
      unsaved.current.set(
        id,
        setTimeout(() => save(id), SAVE_DELAY_MS),
      )
    },
    [save],
  )
  const flush = useCallback(
    async (needed?: string[]) => {
      // What the runtime refused is sent again: what kept it from taking it may be over.
      for (const id of new Set([...unsaved.current.keys(), ...refused.current.keys()])) {
        clearTimeout(unsaved.current.get(id))
        save(id)
      }
      while (sending.current.size > 0) await Promise.allSettled([...sending.current])
      // A config the runtime did not take is in nobody's way but of what plays it.
      const [why] = [...refused.current].filter(([id]) => !needed || needed.includes(id)).map(([, message]) => message)
      if (why !== undefined) throw new Error(why)
    },
    [save],
  )
  // What is still waiting when the page goes away is sent then.
  useEffect(() => () => void flush().catch(() => undefined), [flush])

  return useMemo<Library>(() => {
    const edit = (id: string, apply: (config: OwnedConfig) => OwnedConfig) => {
      const updatedAt = Math.floor(Date.now() / 1000)
      const change = (all: OwnedConfig[] | undefined) => all?.map((config) => (config.id === id ? { ...apply(config), updatedAt } : config))
      // Kept at once where `save` looks: an edit followed by `flush` in the same moment is sent.
      latest.current = { ...latest.current, configs: change(latest.current.configs) }
      // Applied to the collection as it is when its turn comes: one that was read meanwhile is not undone.
      setConfigs(change)
      pending.current.edit(id)
      saveSoon(id)
    }
    return {
      configs,
      sets,
      error,
      flush,
      find: (id) => (id === undefined ? undefined : configs?.find((config) => config.id === id)),
      create: async (name, body, extra) => {
        const known = latest.current.configs?.find((config) => config.id === extra?.id)
        if (known) return known
        const made = {
          nosvibebot: CONFIG_FORMAT,
          id: extra?.id ?? crypto.randomUUID(),
          name,
          ...(extra?.description ? { description: extra.description } : {}),
          ...body,
        } as Config
        // NosVibeBOT refuses what is not a config; then there is none. What it took is kept
        // here as it holds it: a file that left something unsaid has it filled in.
        const [config] = (await attempt(() => inOrder(() => commands.putConfigs([made])))) ?? []
        if (config) put(config)
        return config
      },
      change: (id, apply) =>
        edit(id, (config) => ({ ...config, ...apply({ kind: config.kind, config: config.config } as ConfigBody) }) as OwnedConfig),
      rename: (id, name) => edit(id, (config) => ({ ...config, name })),
      describe: (id, description) => edit(id, (config) => ({ ...config, description })),
      remove: (id) => {
        clearTimeout(unsaved.current.get(id))
        unsaved.current.delete(id)
        pending.current.forget(id)
        refused.current.delete(id)
        setConfigs((all) => all?.filter((config) => config.id !== id))
        void attempt(() => inOrder(() => commands.forgetConfigs([id])))
      },
      createSet: async (name, loadout) => {
        const set: ConfigSet = { id: crypto.randomUUID(), name, loadout }
        if ((await attempt(() => inOrder(() => commands.putSet(set)).then(() => true))) !== true) return undefined
        setSets((all) => all && [...all.filter((other) => other.id !== set.id), set])
        return set
      },
      changeSet: (id, change) => {
        const known = latest.current.sets?.find((set) => set.id === id)
        if (!known) return
        const changed = { ...known, ...change }
        setSets((all) => all?.map((set) => (set.id === id ? changed : set)))
        void attempt(() => inOrder(() => commands.putSet(changed)))
      },
      removeSet: (id) => {
        setSets((all) => all?.filter((set) => set.id !== id))
        void attempt(() => inOrder(() => commands.removeSet(id)))
      },
    }
  }, [configs, sets, error, attempt, inOrder, put, saveSoon, flush])
}
