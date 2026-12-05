import { Icon } from '@nosvibebot/ui'
import { useState } from 'react'
import { commands } from '../bridge/commands.ts'
import type { ToolView } from '../protocol.ts'
import { hrefOf } from '../shared/router.ts'
import { ExternalTools } from './ExternalTools.tsx'
import type { ToolSaid } from './ToolFrames.tsx'

interface Props {
  /** The route after `#tools`: the id of a tool, for its page. */
  path: string[]
  tools: ToolView[]
  said: Record<string, ToolSaid>
}

/** The tools the player allowed, or the page of one. */
export function ToolsPage({ path, tools, said }: Props) {
  if (!path[0]) {
    return (
      <section className="page plugins">
        <h1 className="page-title">External tools</h1>
        <p className="hero-sub">
          Programs on this PC that you allowed to use NosVibeBOT. They are not part of it and nobody reviewed them: each asked you first,
          and does only what is listed here. Some show a page of their own in this window.
        </p>
        <ExternalTools tools={tools} />
      </section>
    )
  }
  const tool = tools.find((t) => t.id === path[0])
  return <ToolHeader key={path[0]} tool={tool} said={tool ? said[tool.id] : undefined} />
}

/**
 * What stands above the page of a tool, and is NosVibeBOT's: whose page it is. The page
 * itself is in a frame under it (ToolFrames), which cannot draw over this.
 */
function ToolHeader({ tool, said }: { tool: ToolView | undefined; said: ToolSaid | undefined }) {
  const [failure, setFailure] = useState<string>()
  const open = (id: string) =>
    commands.openToolWindow(id).then(
      () => setFailure(undefined),
      (e: Error) => setFailure(e.message),
    )

  if (!tool || tool.page === null) {
    return (
      <section className="page">
        <a className="back-link" href={hrefOf(['tools'])}>
          <Icon name="back" />
          External tools
        </a>
        <div className="empty spaced">
          <b>{!tool ? 'There is no such tool' : `${tool.name} shows no page right now`}</b>
          <p>
            {!tool
              ? 'The tools you allowed are listed under External tools.'
              : tool.connected
                ? 'It is connected, but did not say it has a page.'
                : 'It is not running. Start it, and its page shows here.'}
          </p>
        </div>
      </section>
    )
  }
  return (
    <header className="tool-header">
      <div>
        <b>{tool.name}</b>
        {said?.title && <span className="muted"> · {said.title}</span>}
        <p className="muted small">A program on this PC, not part of NosVibeBOT. What it shows below is its own.</p>
      </div>
      {failure && <span className="error small">{failure}</span>}
      <button className="btn btn-line" onClick={() => void open(tool.id)}>
        Open in its own window
      </button>
    </header>
  )
}
