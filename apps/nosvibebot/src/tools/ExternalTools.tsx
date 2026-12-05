import { Icon } from '@nosvibebot/ui'
import { useState } from 'react'
import { commands } from '../bridge/commands.ts'
import type { ToolView } from '../protocol.ts'
import { hrefOf } from '../shared/router.ts'
import { ToolPermissions, fileOf } from './permissions.tsx'

/** The programs the player allowed to use NosVibeBOT through the tool API, each to take back. */
export function ExternalTools({ tools }: { tools: ToolView[] }) {
  const listed = [...tools].sort((a, b) => a.name.localeCompare(b.name))
  // Here and not on the card: a tool that was removed has no card, though keeping that failed.
  const [failure, setFailure] = useState<string>()
  const forget = (tool: ToolView) =>
    commands.forgetTool(tool.id).then(
      () => setFailure(undefined),
      (e: Error) => setFailure(`${tool.name}: ${e.message}`),
    )
  return (
    <section className="pane plugin-group">
      <h3>
        <Icon name="code" />
        External tools
        <span className="count">{listed.length}</span>
      </h3>
      <p className="muted small">
        Programs on this PC that you allowed to use NosVibeBOT. They are not part of it and nobody reviewed them: each asked you first, and
        does only what is listed here.
      </p>
      {failure && (
        <p className="notice-line" data-tone="bad">
          {failure}
        </p>
      )}
      {listed.map((tool) => (
        <ToolCard key={tool.id} tool={tool} onForget={() => void forget(tool)} />
      ))}
      {listed.length === 0 && <p className="muted small">None so far. A program that wants to use NosVibeBOT asks you in this window.</p>}
    </section>
  )
}

function ToolCard({ tool, onForget }: { tool: ToolView; onForget: () => void }) {
  return (
    <article className="plugin-card" data-state={tool.connected ? 'running' : 'off'}>
      <header>
        <div>
          <b>{tool.name}</b>
          <span className="plugin-state">{tool.connected ? 'Connected' : 'Not connected'}</span>
          <p className="muted small tool-path">
            {fileOf(tool.path)} · {tool.path}
          </p>
        </div>
        {tool.page !== null && (
          <a className="btn btn-line" href={hrefOf(['tools', tool.id])}>
            Open
          </a>
        )}
        <button className="btn btn-line" onClick={onForget}>
          Remove
        </button>
      </header>
      <ToolPermissions permissions={tool.permissions} />
    </article>
  )
}
