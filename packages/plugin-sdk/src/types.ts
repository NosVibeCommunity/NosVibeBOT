// The shapes a plugin and its UI exchange that NosVibeBOT has a name for. They are made from
// the Rust types (`pnpm gen:types`), once, into the folder the window keeps them in; a
// plugin names them from here.

export type { Bag } from '../../../apps/nosvibebot/src/generated/Bag.ts'
export type { Category } from '../../../apps/nosvibebot/src/generated/Category.ts'
export type { ClientInfo } from '../../../apps/nosvibebot/src/generated/ClientInfo.ts'
export type { Entity } from '../../../apps/nosvibebot/src/generated/Entity.ts'
export type { GameState } from '../../../apps/nosvibebot/src/generated/GameState.ts'
export type { LogLine } from '../../../apps/nosvibebot/src/generated/LogLine.ts'
export type { Manifest } from '../../../apps/nosvibebot/src/generated/Manifest.ts'
export type { Packet } from '../../../apps/nosvibebot/src/generated/Packet.ts'
export type { PacketBatch } from '../../../apps/nosvibebot/src/generated/PacketBatch.ts'
export type { PacketDirection } from '../../../apps/nosvibebot/src/generated/PacketDirection.ts'
export type { PacketRule } from '../../../apps/nosvibebot/src/generated/PacketRule.ts'
export type { Player } from '../../../apps/nosvibebot/src/generated/Player.ts'
export type { PluginLogLevel } from '../../../apps/nosvibebot/src/generated/PluginLogLevel.ts'
export type { Skill } from '../../../apps/nosvibebot/src/generated/Skill.ts'
