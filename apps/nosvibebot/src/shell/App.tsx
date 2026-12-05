import { QueryClient, QueryClientProvider, useQuery } from '@tanstack/react-query'
import { commands } from '../bridge/commands.ts'
import { LibraryContext, useLibraryStore } from '../features/configs/library.ts'
import { macrosOf } from '../features/macros/Macros.tsx'
import { useCharacters } from '../features/party/useClients.ts'
import { usePlugins } from '../plugins/usePlugins.ts'
import { useCallback, useState } from 'react'
import { ToolFrames, type ToolSaid } from '../tools/ToolFrames.tsx'
import { ToolRequests } from '../tools/ToolRequests.tsx'
import { useTools } from '../tools/useTools.ts'
import { useRoute } from '../shared/router.ts'
import { Welcome } from '../features/welcome/Welcome.tsx'
import { ErrorBoundary } from './ErrorBoundary.tsx'
import { PAGES, type PageContext, pageOf } from './registry.tsx'
import { Shell } from './Shell.tsx'

/**
 * What was asked of NosVibeBOT and answered. An answer is the truth of a moment: asked
 * again whenever something starts to show it. Nothing is retried: what fails here fails
 * for a reason (the game client is gone) that asking again does not change.
 */
const queries = new QueryClient({
  defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false, refetchOnReconnect: false, networkMode: 'always' } },
})

export default function App() {
  return (
    <QueryClientProvider client={queries}>
      <Window />
    </QueryClientProvider>
  )
}

/** The window of NosVibeBOT: the page the route names, with the game clients it is about. */
function Window() {
  const route = useRoute()
  const characters = useCharacters()
  const library = useLibraryStore()
  const plugins = usePlugins()
  // Followed for as long as the window is there: a tool can only ask while somebody may answer.
  const tools = useTools()
  const [said, setSaid] = useState<Record<string, ToolSaid>>({})
  // Whether the player is welcomed first: decided once, by whether a channel was chosen. The
  // welcome sets one before it is done (and may restart NosVibeBOT into another version).
  const settings = useQuery({ queryKey: ['settings'], queryFn: commands.settings, staleTime: 0 }).data
  const [welcome, setWelcome] = useState<'ask' | 'done'>()
  if (settings && welcome === undefined) setWelcome(settings.updateChannel ? 'done' : 'ask')
  const welcomed = useCallback(() => setWelcome('done'), [])

  // Until NosVibeBOT has told which clients and plugins there are, every page would say there are none.
  if (!characters || !plugins || !settings || welcome === undefined) return null
  if (welcome === 'ask') return <Welcome settings={settings} onDone={welcomed} />

  const page = pageOf(route)
  const context: PageContext = {
    path: route[0] === page.key ? route.slice(1) : [],
    characters,
    plugins,
    tools: tools.tools,
    said,
    macros: macrosOf(library.configs),
  }
  const shownTool = page.key === 'tools' ? context.path[0] : undefined
  return (
    <LibraryContext value={library}>
      <Shell page={page} context={context}>
        {/* A page that broke is left behind by going to another. */}
        <ErrorBoundary key={page.key}>{page.render(context)}</ErrorBoundary>
        {/* Always here, so that the pages of tools stay loaded while others are shown. */}
        <ToolFrames
          tools={tools.tools}
          shown={shownTool}
          pages={PAGES.map((p) => p.key)}
          onSaid={(id, words) => setSaid((all) => ({ ...all, [id]: words }))}
        />
      </Shell>
      {/* Over whatever page is shown: the tool waits for the answer. */}
      <ToolRequests requests={tools.requests} />
    </LibraryContext>
  )
}
