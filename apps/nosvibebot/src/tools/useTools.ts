import { useState } from 'react'
import type { ToolRequest, ToolView } from '../protocol.ts'
import { useSubscription } from '../shared/useSubscription.ts'

export interface Tools {
  /** The tools of the tool API the player allowed. */
  tools: ToolView[]
  /** Those that ask to be allowed right now, the one that asked first in front. */
  requests: ToolRequest[]
}

const NONE: Tools = { tools: [], requests: [] }

/**
 * The tools of the tool API (docs/TOOL_API.md), as NosVibeBOT tells them: all of them
 * whenever one asks, is answered, connects or leaves. A tool can only ask to be allowed
 * while this is followed: there is nobody to answer it otherwise.
 */
export function useTools(): Tools {
  const [tools, setTools] = useState(NONE)
  useSubscription({ topic: 'tools' }, (update) => {
    if (update.type === 'tools') {
      setTools({ tools: update.tools, requests: [...update.requests].sort((a, b) => a.request - b.request) })
    }
  })
  return tools
}
