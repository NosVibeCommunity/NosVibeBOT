// Lint rules of the UI (apps/nosvibebot/src, packages, plugins/*/ui). Formatting is Prettier's (.prettierrc.json).
import js from '@eslint/js'
import reactHooks from 'eslint-plugin-react-hooks'
import globals from 'globals'
import tseslint from 'typescript-eslint'

export default tseslint.config(
  {
    ignores: [
      '**/dist/',
      '**/node_modules/',
      'target/',
      'apps/nosvibebot/src-tauri/',
      'apps/dll/',
      'crates/',
      'apps/nosvibebot/src/generated/',
    ],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ['apps/nosvibebot/**/*.{ts,tsx}', 'packages/**/*.{ts,tsx,js}', 'plugins/**/*.{ts,tsx}'],
    languageOptions: { globals: globals.browser },
    plugins: { 'react-hooks': reactHooks },
    rules: {
      'react-hooks/rules-of-hooks': 'error',
      'react-hooks/exhaustive-deps': 'error',
      // A name that starts with `_` says it is unused on purpose.
      '@typescript-eslint/no-unused-vars': ['error', { argsIgnorePattern: '^_', varsIgnorePattern: '^_', caughtErrorsIgnorePattern: '^_' }],
    },
  },
  {
    // Only the bridge of the window talks to the app around it.
    files: ['packages/**/*.{ts,tsx}'],
    rules: {
      'no-restricted-imports': [
        'error',
        { patterns: [{ group: ['@tauri-apps/*'], message: 'Only apps/nosvibebot/src/bridge imports @tauri-apps/api.' }] },
      ],
    },
  },
  {
    files: ['scripts/**/*.mjs', 'eslint.config.mjs', 'apps/nosvibebot/vite.config.ts'],
    languageOptions: { globals: globals.node },
  },
  {
    // The example tools run on Node 22.18 or newer, which has a WebSocket of its own; their pages, in a browser.
    files: ['examples/**/*.{mjs,ts}', 'scripts/isolation-check/*.mjs'],
    languageOptions: { globals: { ...globals.node, ...globals.browser, WebSocket: 'readonly' } },
  },
)
