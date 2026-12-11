import { Icon, type IconName, Switch } from '@nosvibebot/ui'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { useEffect, useState } from 'react'
import { mobbingText, useMobbingLanguage } from '../../../../plugins/mobbing/ui/text.ts'
import { commands } from '../bridge/commands.ts'
import type { PluginCategory, PluginView } from '../protocol.ts'
import { hrefOf } from '../shared/router.ts'
import { PluginSlot } from './PluginSlot.tsx'
import { usePlugins } from './usePlugins.ts'
import { uiOf } from './uis.ts'

/** The categories, in the order they are listed in, with what stands for each. */
const CATEGORIES: { category: PluginCategory; label: string; icon: IconName }[] = [
  { category: 'combat', label: 'Combat', icon: 'star' },
  { category: 'farming', label: 'Farming', icon: 'coin' },
  { category: 'utility', label: 'Utility', icon: 'sliders' },
  { category: 'developer', label: 'Developer', icon: 'code' },
]

export const iconOf = (category: PluginCategory): IconName => CATEGORIES.find((known) => known.category === category)?.icon ?? 'gem'

interface Props {
  /** The route after `#plugins`: the id of a plugin, for its page. */
  path: string[]
  plugins: PluginView[]
}

/** The plugins of NosVibeBOT: all of them, to turn on and off, or the page of one. */
export function PluginsPage({ path, plugins }: Props) {
  return path[0] ? <PluginPage plugin={plugins.find((plugin) => plugin.manifest.id === path[0])} /> : <ManagePlugins plugins={plugins} />
}

export function MobbingWindow({ clientId, contribution }: { clientId: string; contribution: boolean }) {
  const preference = useMobbingLanguage()
  const title = mobbingText(preference).t(contribution ? 'contribution' : 'stats')
  useEffect(() => {
    void getCurrentWindow().setTitle(title).catch(console.error)
  }, [title])
  const plugin = usePlugins()?.find((view) => view.manifest.id === 'mobbing')
  const Window = plugin && uiOf(plugin)?.window
  return plugin && Window ? (
    <PluginSlot plugin={plugin}>
      <Window clientId={clientId} contribution={contribution} />
    </PluginSlot>
  ) : null
}

/** The page a plugin shows. */
function PluginPage({ plugin }: { plugin: PluginView | undefined }) {
  const Page = plugin?.enabled ? uiOf(plugin)?.page : undefined
  if (!plugin || !Page) {
    return (
      <section className="page">
        <a className="back-link" href={hrefOf(['plugins'])}>
          <Icon name="back" />
          Plugins
        </a>
        <div className="empty spaced">
          <b>
            {!plugin
              ? 'There is no such plugin'
              : plugin.enabled
                ? `${plugin.manifest.name} shows no page`
                : `${plugin.manifest.name} is off`}
          </b>
          <p>
            {plugin && !plugin.enabled
              ? 'It is turned off. Turn it on under Plugins.'
              : 'The plugins of this NosVibeBOT are listed under Plugins.'}
          </p>
        </div>
      </section>
    )
  }
  return (
    <section className="page plugin-page">
      <h1 className="page-title">{plugin.manifest.name}</h1>
      <p className="hero-sub">{plugin.manifest.description}</p>
      {/* A plugin that broke is left behind by going to another. */}
      <PluginSlot key={plugin.manifest.id} plugin={plugin}>
        <Page />
      </PluginSlot>
    </section>
  )
}

/** Every plugin compiled into this NosVibeBOT, by category: what it is, what it may do, and whether it is on. */
function ManagePlugins({ plugins }: { plugins: PluginView[] }) {
  return (
    <section className="page plugins">
      <h1 className="page-title">Plugins</h1>
      <p className="hero-sub">
        Plugins are parts of NosVibeBOT that can be turned off. They are built into it: every one listed here was reviewed and came with
        this NosVibeBOT, and none is downloaded later. Programs of your own that use NosVibeBOT are under{' '}
        <a href={hrefOf(['tools'])}>External tools</a>.
      </p>
      {CATEGORIES.map(({ category, label, icon }) => {
        const listed = plugins
          .filter((plugin) => plugin.manifest.category === category)
          .sort((a, b) => a.manifest.name.localeCompare(b.manifest.name))
        if (listed.length === 0) return null
        return (
          <section key={category} className="pane plugin-group">
            <h3>
              <Icon name={icon} />
              {label}
              <span className="count">{listed.length}</span>
            </h3>
            {listed.map((plugin) => (
              <PluginCard key={plugin.manifest.id} plugin={plugin} />
            ))}
          </section>
        )
      })}
      {plugins.length === 0 && (
        <div className="empty">
          <b>No plugins</b>
          <p>This NosVibeBOT was built without any.</p>
        </div>
      )}
    </section>
  )
}

function PluginCard({ plugin }: { plugin: PluginView }) {
  const { manifest, enabled, running, error } = plugin
  const [failure, setFailure] = useState<string>()
  const ui = uiOf(plugin)
  const Settings = enabled ? ui?.settings : undefined

  const turn = (on: boolean) =>
    commands.setPluginEnabled(manifest.id, on).then(
      () => setFailure(undefined),
      (e: Error) => setFailure(e.message),
    )

  return (
    <article className="plugin-card" data-state={!enabled ? 'off' : running ? 'running' : 'failed'}>
      <header>
        <div>
          <b>{manifest.name}</b>
          <span className="plugin-state">{!enabled ? 'Off' : running ? 'Running' : 'Stopped'}</span>
          <p className="muted small">{manifest.description}</p>
        </div>
        {enabled && ui?.page && (
          <a className="btn btn-line" href={hrefOf(['plugins', manifest.id])}>
            Open
          </a>
        )}
        <Switch checked={enabled} onChange={(e) => void turn(e.target.checked)} aria-label={`${manifest.name} is on`} />
      </header>
      {enabled && error && (
        <p className="notice-line" data-tone="bad">
          It stopped: {error}. Turn it off and on again to start it anew.
        </p>
      )}
      {failure && <p className="error">{failure}</p>}
      {manifest.authors.length > 0 && <p className="muted small">By {manifest.authors.join(', ')}</p>}
      {Settings && (
        <div className="plugin-settings">
          <PluginSlot plugin={plugin}>
            <Settings />
          </PluginSlot>
        </div>
      )}
    </article>
  )
}
