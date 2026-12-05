// Checks that the page of a tool, inside NosVibeBOT's window, cannot reach the app
// (docs/EMBEDDING.md, "Why a frame cannot reach NosVibeBOT"). Run it against a debug and a
// release build whenever Tauri or WebView2 changes:
//
//   node scripts/isolation-check/check.mjs
//
// It is a tool like any other: it registers with `ui.embed`, NosVibeBOT asks you, and its
// page shows under External tools. Open it there: the page tries every door it knows, and
// this prints what held. Exits with 1 if anything got through. Node 22 or newer.

import { readFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { fileURLToPath } from 'node:url'

const API = process.env.NOSVIBEBOT_API_ADDR ? `ws://${process.env.NOSVIBEBOT_API_ADDR}` : 'ws://127.0.0.1:47800'
const PAGE = readFileSync(fileURLToPath(new URL('page.html', import.meta.url)))

let failed = false
const server = createServer((request, response) => {
  const path = new URL(request.url, 'http://127.0.0.1').pathname
  if (path === '/') return response.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' }).end(PAGE)
  if (path === '/config') return response.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({ api: API }))
  if (path === '/escaped') {
    // Reached only if the page took over the window.
    console.log('FAIL  the page moved the window to its own address')
    failed = true
    return response.writeHead(200, { 'Content-Type': 'text/html' }).end('<h1>escaped</h1>')
  }
  if (request.method === 'POST' && path === '/report') {
    let body = ''
    request.on('data', (chunk) => (body += chunk))
    request.on('end', () => {
      response.end('ok')
      const line = JSON.parse(body)
      if (!line.info && !line.held) failed = true
      console.log(`${line.info ? 'info' : line.held ? 'held' : 'FAIL'}  ${line.test}: ${line.detail ?? ''}`)
      if (line.test === 'done' || line.test === 'the check broke') {
        console.log(failed ? '\nSomething got through: see FAIL above.' : '\nEverything held.')
        process.exit(failed ? 1 : 0)
      }
    })
    return
  }
  response.writeHead(404).end()
})
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
const page = `http://127.0.0.1:${server.address().port}/`

const socket = new WebSocket(API)
socket.addEventListener('message', ({ data }) => {
  const message = JSON.parse(data)
  if (message.type !== 'response') return
  if (message.error) {
    console.error(`${message.error.code}: ${message.error.message}`)
    process.exit(2)
  }
  console.log('Allowed. Open NosVibeBOT: Plugins > External tools > Isolation check.')
})
socket.addEventListener('open', () => {
  console.log('Registering: allow "Isolation check" in NosVibeBOT.')
  const params = { id: 'isolation-check', name: 'Isolation check', version: '1', permissions: ['ui.embed'], ui: page }
  socket.send(JSON.stringify({ id: 1, method: 'tool.register', params }))
})
socket.addEventListener('close', () => {
  console.error('NosVibeBOT closed the connection.')
  process.exit(2)
})
