import { describe, expect, it } from 'vitest'
import { EMBED_VERSION, mayNavigate, readMessage, themeOf } from './embed.ts'

const said = (message: Record<string, unknown>) => readMessage({ nosvibebot: EMBED_VERSION, ...message })

describe('readMessage', () => {
  it('takes the messages of the protocol', () => {
    expect(said({ type: 'ready' })).toEqual({ type: 'ready' })
    expect(said({ type: 'title', title: '  Farming  ' })).toEqual({ type: 'title', title: 'Farming' })
    expect(said({ type: 'title', title: null })).toEqual({ type: 'title', title: null })
    expect(said({ type: 'badge', badge: 12 })).toEqual({ type: 'badge', badge: '12' })
    expect(said({ type: 'badge', badge: 'new' })).toEqual({ type: 'badge', badge: 'new' })
    expect(said({ type: 'toast', text: 'Done' })).toEqual({ type: 'toast', text: 'Done', tone: 'info' })
    expect(said({ type: 'toast', text: 'Oops', tone: 'bad' })).toEqual({ type: 'toast', text: 'Oops', tone: 'bad' })
    expect(said({ type: 'navigate', route: ['party', '1-2'] })).toEqual({ type: 'navigate', route: ['party', '1-2'] })
  })

  it('takes nothing of another version, or that is not a message', () => {
    expect(readMessage({ type: 'ready' })).toBeUndefined()
    expect(readMessage({ nosvibebot: 2, type: 'ready' })).toBeUndefined()
    expect(readMessage('ready')).toBeUndefined()
    expect(readMessage(null)).toBeUndefined()
    expect(said({ type: 'invoke', cmd: 'about' })).toBeUndefined()
  })

  it('takes no words the window could not show as one plain line', () => {
    expect(said({ type: 'title', title: 'x'.repeat(81) })).toBeUndefined()
    expect(said({ type: 'title', title: 'two\nlines' })).toBeUndefined()
    // Text that turns itself around could pass itself off as something else.
    expect(said({ type: 'title', title: 'NosVibeBOT \u202eevil' })).toBeUndefined()
    expect(said({ type: 'title', title: '   ' })).toBeUndefined()
    expect(said({ type: 'title', title: 7 })).toBeUndefined()
    expect(said({ type: 'badge', badge: 'too long a mark' })).toBeUndefined()
    expect(said({ type: 'badge', badge: -1 })).toBeUndefined()
    expect(said({ type: 'badge', badge: 1.5 })).toBeUndefined()
    expect(said({ type: 'toast', text: 'x'.repeat(201) })).toBeUndefined()
    expect(said({ type: 'toast', text: 'Hi', tone: 'evil' })).toBeUndefined()
  })

  it('takes a route of one or two plain parts, and no more', () => {
    expect(said({ type: 'navigate', route: [] })).toBeUndefined()
    expect(said({ type: 'navigate', route: ['a', 'b', 'c'] })).toBeUndefined()
    expect(said({ type: 'navigate', route: ['party/1'] })).toBeUndefined()
    expect(said({ type: 'navigate', route: ['javascript:alert(1)'] })).toBeUndefined()
    expect(said({ type: 'navigate', route: 'party' })).toBeUndefined()
  })
})

describe('mayNavigate', () => {
  it('lets a page go to a page of the window only', () => {
    expect(mayNavigate(['party'], ['party', 'tools'])).toBe(true)
    expect(mayNavigate(['nowhere'], ['party', 'tools'])).toBe(false)
  })
})

describe('themeOf', () => {
  it('gives the tokens the window has', () => {
    const style = { getPropertyValue: (name: string) => ({ '--accent': ' #f0b44c', '--text': '#efe8d8' })[name] ?? '' }
    expect(themeOf(style)).toEqual({
      nosvibebot: EMBED_VERSION,
      type: 'theme',
      scheme: 'dark',
      tokens: { accent: '#f0b44c', text: '#efe8d8' },
    })
  })
})

describe('@nosvibebot/embed', () => {
  it('sends only what the window takes, as the window reads it', async () => {
    const { connect } = await import('../../../../packages/embed/src/embed.js')
    const posted: unknown[] = []
    const listeners: ((e: MessageEvent) => void)[] = []
    const parent = { postMessage: (message: unknown) => posted.push(message) }
    const view = {
      parent,
      document: { documentElement: { style: { setProperty: () => undefined, colorScheme: '' } } },
      addEventListener: (_: string, listener: (e: MessageEvent) => void) => listeners.push(listener),
      removeEventListener: () => undefined,
    } as unknown as Window
    const host = connect({ window: view })
    for (const listener of listeners) {
      listener({
        data: { nosvibebot: EMBED_VERSION, type: 'visibility', visible: true },
        origin: 'http://tauri.localhost',
        source: parent,
      } as unknown as MessageEvent)
    }
    host.setTitle('Farming')
    host.setTitle(null)
    host.setBadge(12)
    host.setBadge('new')
    host.toast('Done', 'good')
    host.navigate(['party', '1-2'])
    expect(posted).toHaveLength(7)
    for (const message of posted) expect(readMessage(message), JSON.stringify(message)).toBeDefined()
  })
})
