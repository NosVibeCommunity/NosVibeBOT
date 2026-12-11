import { expect, test } from 'vitest'
import { mobbingLanguages, mobbingText } from './text.ts'

test('automatic uses the detected language or falls back to English', () => {
  expect(mobbingText('auto', 'fr-FR').t('stats')).toBe('Statistiques de mobbing')
  expect(mobbingText('auto', 'ja-JP').t('stats')).toBe('Mobbing statistics')
})

test('manual selection overrides detection for labels and number formats', () => {
  expect(mobbingText('en', 'fr-FR').t('stats')).toBe('Mobbing statistics')
  for (const language of Object.keys(mobbingLanguages) as (keyof typeof mobbingLanguages)[]) {
    const text = mobbingText(language, 'en-US')
    expect(text.language).toBe(language)
    expect(text.t('stats')).toBeTruthy()
    expect(text.percent.resolvedOptions().locale).toBe(language)
  }
})
