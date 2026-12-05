import { fileURLToPath } from 'node:url'
import react from '@vitejs/plugin-react'
import { normalizePath, type Plugin } from 'vite'
import { defineConfig } from 'vitest/config'

const repository = fileURLToPath(new URL('../..', import.meta.url))
const inRepository = (path: string) => fileURLToPath(new URL(`../../${path}`, import.meta.url))

const plugins = normalizePath(inRepository('plugins'))
const window = normalizePath(fileURLToPath(new URL('./src/main.tsx', import.meta.url)))

/**
 * The UI of a plugin (plugins/<id>/ui) is outside this folder: the packages it imports by
 * name are those of the window, from apps/nosvibebot/package.json, as if it were in src/.
 * tsconfig.json says the same to TypeScript.
 */
const packagesOfTheWindow: Plugin = {
  name: 'nosvibebot:packages-of-the-window',
  enforce: 'pre',
  resolveId(source, importer, options) {
    // Files of its own folder, and what is resolved already (the aliases below, virtual modules).
    if (!importer || !normalizePath(importer).startsWith(`${plugins}/`) || /^[./\0]|^[a-z]:/i.test(source)) return null
    return this.resolve(source, window, { ...options, skipSelf: true })
  },
}

export default defineConfig({
  plugins: [packagesOfTheWindow, react()],
  resolve: {
    // The packages are read as they are written; tsconfig.json says the same to TypeScript.
    alias: {
      '@nosvibebot/plugin-sdk': inRepository('packages/plugin-sdk/src/index.ts'),
      '@nosvibebot/ui': inRepository('packages/ui/src/index.ts'),
    },
    // What draws the window is one React, also for what a plugin shows.
    dedupe: ['react', 'react-dom'],
  },
  // strictPort: a debug build of the app shows this very address (src-tauri/tauri.conf.json).
  // The headers: a release build serves its CSP (src-tauri/tauri.conf.json) with `frame-ancestors`;
  // this server says the same, so that no page puts the window of a debug build in a frame,
  // and the window frames pages of 127.0.0.1 only.
  server: {
    port: 5173,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**'] },
    fs: { allow: [repository] },
    headers: { 'Content-Security-Policy': "frame-ancestors 'none'; frame-src http://127.0.0.1:*", 'X-Frame-Options': 'DENY' },
    // Nothing of it for other origins: the page of a tool (on 127.0.0.1) would otherwise read it.
    cors: false,
  },
  // The window never reloads on its own account: keep what Vite says where it can be read.
  clearScreen: false,
  test: {
    // The tests of the window, of the packages and of the UIs of the plugins.
    dir: repository,
    include: ['apps/nosvibebot/src/**/*.test.{ts,tsx}', 'packages/*/src/**/*.test.{ts,tsx}', 'plugins/*/ui/**/*.test.{ts,tsx}'],
  },
})
