import { useEffect, useRef, useState } from 'react'
import { commands } from '../bridge/commands.ts'
import type { ToolRequest } from '../protocol.ts'
import { ToolPermissions, fileOf } from './permissions.tsx'

/** How long the question shows before it can be answered with yes. */
const SETTLE_MS = 1200

/**
 * The question a tool of the tool API asks before it may do anything: one at a time, the
 * one that asked first. It goes away when it is answered, or when the tool stops asking.
 */
export function ToolRequests({ requests }: { requests: ToolRequest[] }) {
  const request = requests[0]
  return request ? <Question key={request.request} request={request} waiting={requests.length - 1} /> : null
}

function Question({ request, waiting }: { request: ToolRequest; waiting: number }) {
  const dialog = useRef<HTMLDialogElement>(null)
  const refuse = useRef<HTMLButtonElement>(null)
  const [settled, setSettled] = useState(false)
  const [failure, setFailure] = useState<string>()

  useEffect(() => {
    const el = dialog.current
    // Run twice in development (React's strict mode): an open dialog is not opened again.
    if (el && !el.open) el.showModal()
    // The safe answer has the focus, whatever the dialog would give it to.
    refuse.current?.focus()
    // A question that comes up under the pointer is not answered by the click that was
    // on its way to something else.
    const timer = setTimeout(() => setSettled(true), SETTLE_MS)
    return () => clearTimeout(timer)
  }, [])

  const answer = (allow: boolean) => commands.answerTool(request.request, allow).catch((e: Error) => setFailure(e.message))

  return (
    <dialog
      ref={dialog}
      className="tool-request"
      aria-labelledby="tool-request-title"
      // Closing it without an answer is a no: the tool does not wait for nothing.
      onCancel={(e) => {
        e.preventDefault()
        void answer(false)
      }}
    >
      <h2 id="tool-request-title">A program wants to use NosVibeBOT</h2>
      <dl className="tool-facts">
        <dt>Program</dt>
        <dd>
          <b>{fileOf(request.path)}</b>
          <span className="muted small tool-path">{request.path}</span>
          <span className="muted small">Process {request.pid}, as Windows names it</span>
        </dd>
        <dt>It calls itself</dt>
        <dd>
          <b>{request.name}</b>
          <span className="muted small">
            {request.id}
            {request.version && ` · version ${request.version}`}
          </span>
        </dd>
      </dl>
      {request.again && (
        <p className="notice-line" data-tone="warn">
          A tool with this id was allowed before. {request.again}
        </p>
      )}
      <h3>It wants to</h3>
      <ToolPermissions permissions={request.permissions} />
      <p className="muted small">
        Allow only a program you started yourself and trust: it acts on your account, and what it does there is done by you. You can take
        this back under Plugins.
      </p>
      {failure && <p className="error">{failure}</p>}
      <div className="m-actions">
        {waiting > 0 && (
          <span className="muted small tool-waiting">{waiting === 1 ? 'One more program asks' : `${waiting} more programs ask`}</span>
        )}
        <button ref={refuse} className="btn btn-line" onClick={() => void answer(false)}>
          Do not allow
        </button>
        <button className="btn btn-go" onClick={() => void answer(true)} disabled={!settled}>
          Allow
        </button>
      </div>
    </dialog>
  )
}
