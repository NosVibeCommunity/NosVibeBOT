// What the UI asks of the runtime of NosVibeBOT and what it is told, as the UI sees it.
//
// The shapes are made from the Rust types (crates/game, crates/gamefiles, crates/configs,
// crates/plugin-api and crates/runtime/src/views.rs) by ts-rs, into src/generated: `pnpm gen:types` writes
// them again after a Rust type changed. Nothing in that folder is edited by hand. This file
// names them for the rest of the UI and adds the little that has no Rust type.

import type { Check } from './generated/Check.ts'
import type { Condition } from './generated/Condition.ts'
import type { Config } from './generated/Config.ts'
import type { Step } from './generated/Step.ts'

export type { Area } from './generated/Area.ts'
export type { ArmedMacro } from './generated/ArmedMacro.ts'
export type { Bag } from './generated/Bag.ts'
export type { BagType } from './generated/BagType.ts'
export type { BotAction } from './generated/BotAction.ts'
export type { BotConfig } from './generated/BotConfig.ts'
export type { BotHelp } from './generated/BotHelp.ts'
export type { BotStatus } from './generated/BotStatus.ts'
export type { BotView } from './generated/BotView.ts'
export type { CastTarget } from './generated/CastTarget.ts'
export type { CatalogEntry } from './generated/CatalogEntry.ts'
export type { CatalogKind } from './generated/CatalogKind.ts'
export type { Channel } from './generated/Channel.ts'
export type { CharacterSlot } from './generated/CharacterSlot.ts'
export type { Check } from './generated/Check.ts'
export type { ClientInfo } from './generated/ClientInfo.ts'
export type { ClientLayout } from './generated/ClientLayout.ts'
export type { ClientPing } from './generated/ClientPing.ts'
export type { ClientStatus } from './generated/ClientStatus.ts'
export type { Integrity } from './generated/Integrity.ts'
export type { Cmp } from './generated/Cmp.ts'
export type { CombatConfig } from './generated/CombatConfig.ts'
export type { Companion } from './generated/Companion.ts'
export type { CompanionKind } from './generated/CompanionKind.ts'
export type { CompanionSkill } from './generated/CompanionSkill.ts'
export type { Condition } from './generated/Condition.ts'
export type { ConditionMatch } from './generated/ConditionMatch.ts'
export type { Config } from './generated/Config.ts'
export type { ConfigBody } from './generated/ConfigBody.ts'
export type { ConfigKind } from './generated/ConfigKind.ts'
export type { ConfigSet } from './generated/ConfigSet.ts'
export type { Cooldown } from './generated/Cooldown.ts'
export type { DropConfig } from './generated/DropConfig.ts'
export type { DropFilter } from './generated/DropFilter.ts'
export type { DropItem } from './generated/DropItem.ts'
export type { Entity } from './generated/Entity.ts'
export type { EntityChanges } from './generated/EntityChanges.ts'
export type { EntityKey } from './generated/EntityKey.ts'
export type { EntityMove } from './generated/EntityMove.ts'
export type { EntityType } from './generated/EntityType.ts'
export type { Family } from './generated/Family.ts'
export type { Friend } from './generated/Friend.ts'
export type { GameRef } from './generated/GameRef.ts'
export type { GameState } from './generated/GameState.ts'
export type { Gauge } from './generated/Gauge.ts'
export type { ImageRef } from './generated/ImageRef.ts'
export type { InventoryItem } from './generated/InventoryItem.ts'
export type { Item } from './generated/Item.ts'
export type { ItemKind } from './generated/ItemKind.ts'
export type { ItemRule } from './generated/ItemRule.ts'
export type { ItemsConfig } from './generated/ItemsConfig.ts'
export type { LayoutCheck } from './generated/LayoutCheck.ts'
export type { LayoutProbed } from './generated/LayoutProbed.ts'
export type { LayoutReport } from './generated/LayoutReport.ts'
export type { LayoutTarget } from './generated/LayoutTarget.ts'
export type { Loadout } from './generated/Loadout.ts'
export type { LogLevel } from './generated/LogLevel.ts'
export type { MacroBotConfigs } from './generated/MacroBotConfigs.ts'
export type { MacroCharacter } from './generated/MacroCharacter.ts'
export type { MacroConfig } from './generated/MacroConfig.ts'
export type { MacroLogLine } from './generated/MacroLogLine.ts'
export type { MacroMember } from './generated/MacroMember.ts'
export type { MacroRun } from './generated/MacroRun.ts'
export type { MacrosView } from './generated/MacrosView.ts'
export type { Map as GameMap } from './generated/Map.ts'
export type { Monster } from './generated/Monster.ts'
export type { MonsterFilter } from './generated/MonsterFilter.ts'
export type { MonsterKind } from './generated/MonsterKind.ts'
export type { Npc } from './generated/Npc.ts'
export type { Packet } from './generated/Packet.ts'
export type { PacketDirection } from './generated/PacketDirection.ts'
export type { PacketRule } from './generated/PacketRule.ts'
export type { PacketsConfig } from './generated/PacketsConfig.ts'
export type { PathPoint } from './generated/PathPoint.ts'
export type { Permission } from './generated/Permission.ts'
export type { Category as PluginCategory } from './generated/Category.ts'
export type { Manifest as PluginManifest } from './generated/Manifest.ts'
export type { PluginView } from './generated/PluginView.ts'
export type { ToolRequest } from './generated/ToolRequest.ts'
export type { ToolView } from './generated/ToolView.ts'
export type { Player } from './generated/Player.ts'
export type { PlayerClass } from './generated/PlayerClass.ts'
export type { PointKind } from './generated/PointKind.ts'
export type { Portal } from './generated/Portal.ts'
export type { Position } from './generated/Position.ts'
export type { Program } from './generated/Program.ts'
export type { Route } from './generated/Route.ts'
export type { RoutePoint } from './generated/RoutePoint.ts'
export type { RunState } from './generated/RunState.ts'
export type { Screen } from './generated/Screen.ts'
export type { Server } from './generated/Server.ts'
export type { DiscordView } from './generated/DiscordView.ts'
export type { SettingsView } from './generated/SettingsView.ts'
export type { Skill } from './generated/Skill.ts'
export type { SkillRule } from './generated/SkillRule.ts'
export type { SkillsConfig } from './generated/SkillsConfig.ts'
export type { SkillsView } from './generated/SkillsView.ts'
export type { SkillTarget } from './generated/SkillTarget.ts'
export type { Step } from './generated/Step.ts'
export type { Title } from './generated/Title.ts'
export type { Topic } from './generated/Topic.ts'
export type { Trigger } from './generated/Trigger.ts'
export type { Update } from './generated/Update.ts'
export type { UpdateChannel } from './generated/UpdateChannel.ts'
export type { UpdateState } from './generated/UpdateState.ts'
export type { UpdatesView } from './generated/UpdatesView.ts'

/** The format configs are written in now: `FORMAT` of crates/configs/src/config.rs. */
export const CONFIG_FORMAT = 1

/** The macro API macros are written for now: `MACRO_API` of crates/configs/src/macros.rs. */
export const MACRO_API = 1

/** A config of the player's collection, with when its file was last written. */
export type OwnedConfig = Config & {
  /** Unix seconds. */
  updatedAt: number
}

export type ConditionType = Condition['type']
export type StepType = Step['type']
export type CheckType = Check['type']

/** What the layout editor looks up in an executable; see apps/dll/src/peek/peek.hpp. */
export type LayoutProbe = { pattern: string; operand?: number } | { class: string }

/** What it finds. Addresses are `0x` hex strings. */
export type LayoutProbeResult = {
  count?: number
  matches?: { address: string; operand?: string; operandInImage?: boolean }[]
  classes?: { vmt: string; size: string }[]
  error?: string
}
