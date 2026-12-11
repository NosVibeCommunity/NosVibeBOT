// What the UI asks of the app around it: one command per request, each answered with a
// result or failing with why (apps/nosvibebot/src-tauri/src/commands). Nothing here leaves
// the PC: the UI is the window of NosVibeBOT, and these are calls into it.
//
// This folder is the only code that imports @tauri-apps/api.

import { invoke, isTauri } from '@tauri-apps/api/core'
import type {
  Bag,
  BotView,
  CatalogEntry,
  CatalogKind,
  Config,
  ConfigSet,
  LayoutProbed,
  LayoutReport,
  LayoutTarget,
  Loadout,
  MacroMember,
  OwnedConfig,
  PacketDirection,
  PacketRule,
  Position,
  DiscordView,
  SettingsView,
  SkillsView,
  UpdateChannel,
  UpdatesView,
} from '../protocol.ts'

/** Calls a command of the app. A failure is an `Error` that says why, in words for the player. */
async function ask<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args)
  } catch (e) {
    throw new Error(typeof e === 'string' ? e : ((e as Error | undefined)?.message ?? String(e)), { cause: e })
  }
}

/** Where NosVibeBOT keeps what it knows, and which NosVibeBOT this is. */
export interface About {
  version: string
  dataFolder: string
}

/** A layout file, without what it says. */
export interface LayoutFile {
  gameVersion: string
  /** When the file was last written, in Unix seconds. */
  updatedAt: number
  counts: Record<string, number>
  /** Why the file cannot be used, if it cannot. */
  problem?: string
}

/** Whether there is an app behind the page: not in a browser that opened the dev server's address. */
export const inApp = isTauri

export const commands = {
  // ---- the game clients -------------------------------------------------------------------
  /** Loads the DLL into a game client and waits for it to connect. */
  /** A client that is not the official game client is injected only `atOwnRisk`, which the player confirmed. */
  inject: (clientId: string, atOwnRisk = false) => ask<void>('inject', { clientId, atOwnRisk }),

  // ---- the character of a connected client ---------------------------------------------------
  inventory: (clientId: string) => ask<Bag[]>('inventory', { clientId }),
  skills: (clientId: string) => ask<SkillsView>('skills', { clientId }),
  /** The packets the client drops for its session, apart from what a packets config drops. */
  sessionPackets: (clientId: string) => ask<PacketRule[]>('session_packets', { clientId }),
  /** Adds some to those and takes others away, as they are by then; answers what the session drops now. */
  changeSessionPackets: (clientId: string, change: { block?: PacketRule[]; unblock?: PacketRule[] }) =>
    ask<PacketRule[]>('change_session_packets', { clientId, block: change.block ?? [], unblock: change.unblock ?? [] }),
  /** Adds a packet to the client's traffic. */
  sendPacket: (clientId: string, direction: PacketDirection, text: string) => ask<void>('send_packet', { clientId, direction, text }),
  /** Every kind of monster, item or skill the game knows that matches, the closest first. */
  searchCatalog: (clientId: string, kind: CatalogKind, query: string) => ask<CatalogEntry[]>('search_catalog', { clientId, kind, query }),
  /**
   * How the bot walks a route of a map around its walls: for each point, the cells where the way to the next one
   * turns, the next point last (`null` where there is no way), and from the last point back to the first if the route
   * is `closed`. `null` if the game files have no cell grid of the map.
   */
  routeWays: (clientId: string, mapId: number, points: Position[], closed: boolean) =>
    ask<(Position[] | null)[] | null>('route_ways', { clientId, mapId, points, closed }),

  // ---- its bot ----------------------------------------------------------------------------------
  bot: (clientId: string, characterId: number) => ask<BotView>('bot', { clientId, characterId }),
  /** The configs a character plays, and nothing else; unlike `bot`, asking changes nothing about the client. */
  loadout: (clientId: string, characterId: number) => ask<Loadout>('loadout', { clientId, characterId }),
  /**
   * Says which configs of the library a character plays. A running bot follows. Fails if
   * another character is in the game on that client by now.
   */
  equip: (clientId: string, characterId: number, loadout: Loadout) => ask<BotView>('equip', { clientId, characterId, loadout }),
  /** Starts the bot of a character. Fails if another character is in the game on that client by now. */
  startBot: (clientId: string, characterId: number) => ask<void>('start_bot', { clientId, characterId }),
  /** Answers whether the bot was running. */
  stopBot: (clientId: string) => ask<boolean>('stop_bot', { clientId }),

  // ---- its macros ---------------------------------------------------------------------------------
  /** Starts a macro of the library; answers with the id of the run. */
  runMacro: (clientId: string, macroId: string, members: MacroMember[]) => ask<string>('run_macro', { clientId, macroId, members }),
  /** Stops one run, or every run on the client without `runId`. */
  stopMacro: (clientId: string, runId?: string) => ask<number>('stop_macro', { clientId, runId }),
  armMacro: (clientId: string, macroId: string, members: MacroMember[]) => ask<void>('arm_macro', { clientId, macroId, members }),
  disarmMacro: (clientId: string, macroId: string) => ask<void>('disarm_macro', { clientId, macroId }),

  // ---- the player's configs and sets ---------------------------------------------------------------
  library: () => ask<{ configs: OwnedConfig[]; sets: ConfigSet[] }>('library'),
  /**
   * Takes configs as they are now: made, or changed. Whatever plays them follows. Answers
   * with them as NosVibeBOT holds them: what a file left unsaid is filled in. Fails if one is
   * not a config, or could not be saved.
   */
  putConfigs: (configs: Config[]) => ask<OwnedConfig[]>('put_configs', { configs }),
  /** Deletes configs: nothing plays them any more. */
  forgetConfigs: (ids: string[]) => ask<void>('forget_configs', { ids }),
  /** Keeps a set: a new one, or one that changed. */
  putSet: (set: ConfigSet) => ask<void>('put_set', { set }),
  removeSet: (id: string) => ask<void>('remove_set', { id }),

  // ---- the layouts of the game client ----------------------------------------------------------------
  layouts: () => ask<{ folder: string; layouts: LayoutFile[] }>('layouts'),
  layout: (version: string) => ask<unknown>('layout', { version }),
  saveLayout: (version: string, data: unknown) => ask<void>('save_layout', { version, data }),
  removeLayout: (version: string) => ask<void>('remove_layout', { version }),
  /** Checks a layout against an executable. Fails if nothing could be checked. */
  checkLayout: (target: LayoutTarget, layout: unknown) => ask<LayoutReport>('check_layout', { target, layout }),
  /** Looks a pattern or a class name up in an executable. */
  probeLayout: (target: LayoutTarget, probe: unknown) => ask<LayoutProbed>('probe_layout', { target, probe }),
  /** A layout with every entry this NosVibeBOT needs and no values. */
  layoutTemplate: () => ask<unknown>('layout_template'),

  // ---- the plugins -------------------------------------------------------------------------------------
  /** Turns a plugin on or off, now and for the next time NosVibeBOT starts. */
  setPluginEnabled: (id: string, enabled: boolean) => ask<void>('set_plugin_enabled', { id, enabled }),
  /**
   * Asks a plugin something for its UI, about a character in the game on a client or about
   * nothing in particular. What it takes and answers is between the two. Fails if another
   * character plays on that client by now.
   */
  pluginCall: (id: string, about: { clientId: string; characterId: number } | undefined, method: string, params: unknown) =>
    ask<unknown>('plugin_call', { id, clientId: about?.clientId, characterId: about?.characterId, method, params: params ?? null }),

  // ---- the tools of the tool API ---------------------------------------------------------------------
  /** Answers a tool that asks to be allowed; `request` is what it asked with. */
  answerTool: (request: number, allow: boolean) => ask<void>('answer_tool', { request, allow }),
  /** Takes back what a tool was allowed: it may do nothing from now on, and asks again the next time. */
  forgetTool: (id: string) => ask<void>('forget_tool', { id }),
  /** Where the page of a tool is, while it serves one (docs/EMBEDDING.md). */
  toolPage: (id: string, connection: number) => ask<string>('tool_page', { id, connection }),
  /** Shows the page of a tool in a window of its own. */
  openToolWindow: (id: string) => ask<void>('open_tool_window', { id }),
  openMobbingWindow: (clientId: string, title: string, contribution: boolean) =>
    ask<void>('open_mobbing_window', { clientId, title, contribution }),
  pinMobbingWindow: (pinned: boolean) => ask<void>('pin_mobbing_window', { pinned }),

  // ---- NosVibeBOT itself ----------------------------------------------------------------------------------
  about: () => ask<About>('about'),
  /** Shows a folder of NosVibeBOT in the file explorer. */
  openFolder: (folder: 'data' | 'layouts') => ask<void>('open_folder', { folder }),
  settings: () => ask<SettingsView>('settings'),
  /** Sets the folder of the game's data files, or forgets it. The answer says why a folder cannot be used. */
  setGameData: (path: string | undefined) => ask<SettingsView>('set_game_data', { path }),
  discord: () => ask<DiscordView>('discord'),
  openDiscord: () => ask<void>('open_discord'),
  setMinimizeToTray: (on: boolean) => ask<SettingsView>('set_minimize_to_tray', { on }),
  setAnonymousNames: (on: boolean) => ask<SettingsView>('set_anonymous_names', { on }),
  shuffleNames: () => ask<SettingsView>('shuffle_names'),
  /** The names chosen for characters, by character id; an empty one is no choice. */
  chooseNames: (chosen: Record<number, string>) => ask<SettingsView>('choose_names', { chosen }),

  // ---- updates ------------------------------------------------------------------------------------------
  /** Sets the channel NosVibeBOT updates from, and looks there at once; the `updates` topic tells how it goes. */
  setUpdateChannel: (channel: UpdateChannel) => ask<SettingsView>('set_update_channel', { channel }),
  /** Looks for a newer version now, and downloads it. Answers at once; the `updates` topic tells the rest. */
  checkForUpdates: () => ask<UpdatesView>('check_for_updates'),
  /** Installs the update that is downloaded: NosVibeBOT closes and starts again in the new version. */
  applyUpdate: () => ask<void>('apply_update'),
}
