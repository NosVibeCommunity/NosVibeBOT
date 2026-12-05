import { Component, type ErrorInfo, type ReactNode } from 'react'

interface Props {
  /** What broke, in the words of the heading: a page, unless it says otherwise. */
  what?: string
  /** Shows nothing in place of what broke: for something small next to what else is shown. */
  quiet?: boolean
  children: ReactNode
}

/** Shows what broke in place of a page that could not be drawn, and leaves the rest of the window alone. */
export class ErrorBoundary extends Component<Props, { error?: Error }> {
  state: { error?: Error } = {}

  static getDerivedStateFromError(error: Error) {
    return { error }
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error(`[nosvibebot] ${this.props.what ?? 'a page'} could not be drawn`, error, info.componentStack)
  }

  render() {
    const { error } = this.state
    if (!error) return this.props.children
    if (this.props.quiet) return null
    return (
      // A page takes the room of a page; a part of one, the room it stood in.
      <section className={this.props.what ? undefined : 'page'}>
        <div className="empty spaced">
          <b>{this.props.what ?? 'This page'} broke</b>
          <p>{error.message || String(error)}</p>
          <button className="btn btn-line" onClick={() => this.setState({ error: undefined })}>
            Try again
          </button>
        </div>
      </section>
    )
  }
}
