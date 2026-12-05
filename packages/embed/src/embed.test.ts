import { describe, expect, it } from 'vitest'
import { VERSION, connect } from './embed.js'

/** A page inside a window: what it posts to its parent, and messages to give it. */
function framed() {
  const posted: { message: Record<string, unknown>; origin: string }[] = []
  const listeners = new Set<(e: MessageEvent) => void>()
  const properties: Record<string, string> = {}
  const parent = { postMessage: (message: Record<string, unknown>, origin: string) => posted.push({ message, origin }) }
  const style = { setProperty: (name: string, value: string) => (properties[name] = value), colorScheme: '' }
  const view = {
    parent,
    document: { documentElement: { style } },
    addEventListener: (_: string, listener: (e: MessageEvent) => void) => listeners.add(listener),
    removeEventListener: (_: string, listener: (e: MessageEvent) => void) => listeners.delete(listener),
  }
  const receive = (data: unknown, origin = 'http://tauri.localhost', source: unknown = parent) => {
    for (const listener of listeners) listener({ data, origin, source } as MessageEvent)
  }
  return { view: view as unknown as Window, posted, receive, properties, style }
}

describe('connect', () => {
  it('says it is ready, and says nothing more until the window answered', () => {
    const { view, posted } = framed()
    const host = connect({ window: view })
    host.setTitle('Hi')
    expect(posted).toEqual([{ message: { nosvibebot: VERSION, type: 'ready' }, origin: '*' }])
  })

  it('tells the window what it said before it answered, once it does', () => {
    const { view, posted, receive } = framed()
    const host = connect({ window: view })
    host.setTitle('First')
    host.setTitle('Second')
    host.setBadge(2)
    for (const text of ['a', 'b', 'c', 'd']) host.toast(text)
    host.navigate('party')
    receive({ nosvibebot: VERSION, type: 'theme', scheme: 'dark', tokens: {} })
    receive({ nosvibebot: VERSION, type: 'visibility', visible: true })
    expect(posted.slice(1).map(({ message }) => message)).toEqual([
      { nosvibebot: VERSION, type: 'title', title: 'Second' },
      { nosvibebot: VERSION, type: 'badge', badge: 2 },
      ...['a', 'b', 'c'].map((text) => ({ nosvibebot: VERSION, type: 'toast', text, tone: 'info' })),
    ])
    expect(posted.slice(1).every(({ origin }) => origin === 'http://tauri.localhost')).toBe(true)
  })

  it('takes the theme and the visibility of the window, and talks to it only then', () => {
    const { view, posted, receive, properties, style } = framed()
    const host = connect({ window: view })
    const themes: unknown[] = []
    host.onTheme((theme) => themes.push(theme))
    receive({ nosvibebot: VERSION, type: 'theme', scheme: 'dark', tokens: { accent: '#f0b44c', 'bad name!': 'x' } })
    receive({ nosvibebot: VERSION, type: 'visibility', visible: false })
    expect(properties).toEqual({ '--np-accent': '#f0b44c' })
    expect(style.colorScheme).toBe('dark')
    expect(themes).toHaveLength(1)
    expect(host.visible).toBe(false)

    host.setTitle('Farming')
    host.setBadge(3)
    host.toast('Done', 'good')
    host.navigate('party')
    expect(posted.slice(1)).toEqual([
      { message: { nosvibebot: VERSION, type: 'title', title: 'Farming' }, origin: 'http://tauri.localhost' },
      { message: { nosvibebot: VERSION, type: 'badge', badge: 3 }, origin: 'http://tauri.localhost' },
      { message: { nosvibebot: VERSION, type: 'toast', text: 'Done', tone: 'good' }, origin: 'http://tauri.localhost' },
      { message: { nosvibebot: VERSION, type: 'navigate', route: ['party'] }, origin: 'http://tauri.localhost' },
    ])
  })

  it('listens to the window only: not to other frames, other sites or other versions', () => {
    const { view, receive, properties } = framed()
    const host = connect({ window: view })
    const theme = { nosvibebot: VERSION, type: 'theme', scheme: 'dark', tokens: { accent: 'red' } }
    receive(theme, 'http://evil.example')
    receive(theme, 'http://tauri.localhost', {})
    receive({ ...theme, nosvibebot: 2 })
    expect(properties).toEqual({})
    expect(host.theme).toBeUndefined()
  })

  it('does nothing outside a window', () => {
    const { view, posted } = framed()
    const alone = { ...view, parent: undefined } as unknown as Window
    ;(alone as unknown as { parent: Window }).parent = alone
    const host = connect({ window: alone })
    host.toast('Hi')
    expect(host.embedded).toBe(false)
    expect(posted).toEqual([])
  })
})
