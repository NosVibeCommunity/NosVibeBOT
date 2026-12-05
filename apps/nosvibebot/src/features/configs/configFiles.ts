// Configs as `.yaml` files, as somebody passes one on: dropped into NosVibeBOT, they become
// configs of its library. The YAML library is only fetched when a file is read.

import { CONFIG_KINDS } from './library.ts'
import type { ConfigBody } from '../../protocol.ts'

/**
 * What a file of a config says: its name and its content. Throws, in words for a person,
 * if it is not such a file. Whether the content makes sense is for the runtime to say.
 */
export async function readConfigFile(file: File): Promise<{ name: string; description?: string; body: ConfigBody }> {
  const { parse } = await import('yaml')
  let parsed: unknown
  try {
    parsed = parse(await file.text())
  } catch {
    throw new Error(`${file.name} is not a YAML file.`)
  }
  const { name, description, kind, config } = (parsed ?? {}) as Record<string, unknown>
  if (typeof kind !== 'string' || !(CONFIG_KINDS as string[]).includes(kind) || config === null || typeof config !== 'object') {
    throw new Error(`${file.name} is not a NosVibeBOT config.`)
  }
  const fallback = file.name.replace(/(\.\w+)?\.ya?ml$/i, '')
  return {
    name: typeof name === 'string' && name.trim() ? name.trim() : fallback,
    description: typeof description === 'string' ? description.trim() : undefined,
    body: { kind, config } as ConfigBody,
  }
}
