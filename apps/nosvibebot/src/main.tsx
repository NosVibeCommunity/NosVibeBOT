import '@fontsource/barlow/400.css'
import '@fontsource/barlow/400-italic.css'
import '@fontsource/barlow/500.css'
import '@fontsource/barlow/600.css'
import '@fontsource/barlow/700.css'
import '@fontsource/barlow-condensed/500.css'
import '@fontsource/barlow-condensed/600.css'
import '@fontsource/barlow-condensed/700.css'
import '@fontsource/jetbrains-mono/400.css'
import '@fontsource/jetbrains-mono/500.css'
import '@fontsource/jetbrains-mono/600.css'
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { inApp } from './bridge/commands.ts'
import { MobbingWindow } from './plugins/Plugins.tsx'
import App from './shell/App.tsx'
import './styles.css'

// The window inside somebody's frame (a tool's page that loads it, in a build that lets
// it) does not start: it would be the app, clicked through a page that is not.
if (window.top !== window.self) {
  throw new Error('NosVibeBOT does not run inside a frame')
}

const params = new URLSearchParams(window.location.search)
const mobbingClient = params.get('mobbingClient')

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    {inApp() ? (
      mobbingClient === null ? (
        <App />
      ) : (
        <MobbingWindow clientId={mobbingClient} contribution={params.get('contribution') === 'true'} />
      )
    ) : (
      // The dev server's page, opened in a browser: there is no NosVibeBOT behind it.
      <div className="empty">
        <b>This is the window of NosVibeBOT</b>
        <p>It only works inside the NosVibeBOT app. Start NosVibeBOT to use it.</p>
      </div>
    )}
  </StrictMode>,
)
