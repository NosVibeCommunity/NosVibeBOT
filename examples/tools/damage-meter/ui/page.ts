// SPDX-License-Identifier: MIT
// The page of the damage meter, inside NosVibeBOT's window. It gets the counts from its own
// program (../src/main.ts) at /state, and turns the meter on and off there; from NosVibeBOT
// it gets the theme, and shows its title and a toast (@nosvibebot/embed).

import { connect } from '@nosvibebot/embed'
import type { Row, Snapshot } from '../src/meter.ts'
import {
  BY_DAMAGE,
  type Column,
  type Sort,
  amount,
  criticalRate,
  duration,
  perSecond,
  percent,
  shortAmount,
  sortBy,
  sorted,
  total,
} from './table.ts'

interface State {
  clients: { id: string; name: string; map: string }[]
  client?: string
  meter?: Snapshot
}

/** The portrait icons the game files have none of: not asked for again with every refresh. */
const missing = new Set<string>()

const COLUMNS: { column: Column; label: string; title?: string }[] = [
  { column: 'name', label: 'Character' },
  { column: 'damage', label: 'Damage', title: 'Everything it dealt, its pets and partner included' },
  { column: 'dps', label: 'DPS', title: 'Damage per second, over the time the meter counted' },
  { column: 'hits', label: 'Hits', title: 'Its own hits that landed' },
  { column: 'criticals', label: 'Crit', title: 'How many of its own hits were critical' },
  { column: 'maxHit', label: 'Max hit' },
  { column: 'kills', label: 'Kills', title: 'Monsters it dealt the last hit to' },
  { column: 'deaths', label: 'Deaths' },
]

/** How often the page asks its program for the counts: often while it is seen. */
const SEEN_MS = 500
const HIDDEN_MS = 5000

const nosvibebot = connect()
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T
const text = (value: unknown) => String(value ?? '').replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`)

let state: State = { clients: [] }
let chosen: string | undefined
let sort: Sort = BY_DAMAGE
let shownClients = ''
let every = SEEN_MS

async function ask(path: string, method = 'GET'): Promise<void> {
  try {
    // The header tells the program the page asks, and not a form of another website.
    const response = await fetch(path, { method, headers: method === 'POST' ? { 'X-Damage-Meter': '1' } : {} })
    if (!response.ok) throw new Error((await response.text()) || `the program answered ${response.status}`)
    state = await response.json()
    $('error').hidden = true
  } catch (e) {
    $('error').textContent = (e as Error).message
    $('error').hidden = false
  }
  render()
}

const refresh = () => ask(`/state${chosen ? `?client=${encodeURIComponent(chosen)}` : ''}`)
const act = (path: string) =>
  state.client && ask(`${path}${path.includes('?') ? '&' : '?'}client=${encodeURIComponent(state.client)}`, 'POST')

function render() {
  const { clients, client, meter } = state
  $('nobody').hidden = clients.length > 0
  $('meter').hidden = clients.length === 0
  if (!client || !meter) return nosvibebot.setTitle(null)

  // The list of clients, only when it changed: a list open in the player's hand stays open.
  const listed = JSON.stringify(clients)
  if (listed !== shownClients) {
    shownClients = listed
    $('client').innerHTML = clients.map((c) => `<option value="${text(c.id)}">${text(c.name)} · ${text(c.map)}</option>`).join('')
  }
  $<HTMLSelectElement>('client').value = client

  const on = meter.on
  $('state').textContent = on ? 'Counting' : 'Off'
  $('state').toggleAttribute('data-on', on)
  $('switch').textContent = on ? 'Stop' : 'Start'
  $('switch').className = `button ${on ? 'stop' : 'go'}`
  $<HTMLButtonElement>('reset').disabled = meter.rows.length === 0 && meter.elapsedMs === 0

  const rows = sorted(meter.rows, sort, meter.elapsedMs)
  const all = rows.reduce((sum, row) => sum + total(row), 0)
  const most = rows.reduce((top, row) => Math.max(top, total(row)), 0)
  $('time').textContent = duration(meter.elapsedMs)
  $('damage').textContent = shortAmount(all)
  $('damage').title = amount(all)
  $('dps').textContent = amount(meter.elapsedMs >= 1000 ? all / (meter.elapsedMs / 1000) : 0)
  $('count').textContent = String(rows.length)
  nosvibebot.setTitle(on ? `Counting, ${duration(meter.elapsedMs)}` : null)

  $('frame').hidden = rows.length === 0
  $('empty').hidden = rows.length > 0
  if (rows.length === 0) {
    $('empty').querySelector('b')!.textContent = on ? 'Nothing has been hit yet' : 'The meter is off'
    $('empty').querySelector('p')!.textContent =
      `${on ? 'Every hit on the map is counted from here on' : 'Start it to count every hit on the map'}: the character’s, its pets’ and partner’s, and everyone else’s.`
    return
  }
  $('headings').innerHTML =
    '<th class="rank" scope="col">#</th>' +
    COLUMNS.map(({ column, label, title }) => {
      const active = sort.by === column
      const order = active ? ` aria-sort="${sort.descending ? 'descending' : 'ascending'}"` : ''
      const arrow = `<span class="arrow"${active ? ' data-active' : ''}${active && sort.descending ? ' data-down' : ''}></span>`
      return `<th scope="col"${column === 'name' ? ' data-text' : ''}${order}><button type="button" data-column="${column}" title="${text(title ?? '')}">${label}${arrow}</button></th>`
    }).join('')
  $('rows').innerHTML = rows.map((row, index) => line(row, index + 1, all, most, meter.elapsedMs)).join('')
}

function line(row: Row, place: number, all: number, most: number, elapsedMs: number): string {
  const dealt = total(row)
  const tint = row.class
    ? `var(--class-${row.class === 'martial_artist' ? 'martial' : row.class}, var(--np-muted, #888))`
    : 'var(--np-muted, #888)'
  const pets =
    row.companionDamage > 0 ? `<small title="Dealt by its pets and partner">pets ${shortAmount(row.companionDamage)}</small>` : ''
  return `<tr${row.isSelf ? ' data-self' : ''} style="--tint: ${tint}; --fill: ${most > 0 ? dealt / most : 0}">
    <td class="rank">${place}</td>
    <th scope="row" class="name">${row.portrait === undefined || missing.has(`${row.portrait}`) ? '<i></i>' : `<img class="portrait" alt="" src="/portrait/${row.portrait}.png" />`}<span>${text(row.name)}</span>${row.isSelf ? '<em>you</em>' : ''}</th>
    <td class="damage"><span class="fill"></span><b>${amount(dealt)}</b><small>${percent(all > 0 ? dealt / all : 0)}</small>${pets}</td>
    <td>${amount(perSecond(row, elapsedMs))}</td>
    <td title="${amount(row.misses)} missed">${amount(row.hits)}</td>
    <td title="${amount(row.criticals)} critical">${percent(criticalRate(row))}</td>
    <td>${amount(row.maxHit)}</td>
    <td>${amount(row.kills)}</td>
    <td${row.deaths > 0 ? ' data-bad' : ''}>${amount(row.deaths)}</td>
  </tr>`
}

// A portrait the game files have none of: the dot of its class colour instead.
$('rows').addEventListener(
  'error',
  (e) => {
    const image = e.target as HTMLElement
    if (!image.classList.contains('portrait')) return
    const icon = /\/portrait\/(\d+)\.png$/.exec((image as HTMLImageElement).src)?.[1]
    if (icon) missing.add(icon)
    image.replaceWith(document.createElement('i'))
  },
  true,
)
$('client').addEventListener('change', (e) => {
  chosen = (e.target as HTMLSelectElement).value
  void refresh()
})
$('switch').addEventListener('click', () => act(`/switch?on=${state.meter?.on ? 0 : 1}`))
$('reset').addEventListener('click', () => act('/reset'))
$('headings').addEventListener('click', (e) => {
  const column = (e.target as HTMLElement).closest<HTMLElement>('[data-column]')?.dataset.column as Column | undefined
  if (!column) return
  sort = sortBy(sort, column)
  render()
})

// The page is kept loaded while another one of the window is looked at: ask less then.
nosvibebot.onVisibility((visible) => {
  every = visible ? SEEN_MS : HIDDEN_MS
})
async function loop() {
  await refresh()
  setTimeout(loop, every)
}
void loop()
