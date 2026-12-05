import { Button, Chip, Divider, Field, Icon, IconButton, Search, Segmented, Select, Toolbar } from '@nosvibebot/ui'
import { type FormEvent, useEffect, useMemo, useRef, useState } from 'react'
import { commands } from '../../bridge/commands.ts'
import type { Packet, PacketDirection, PacketRule } from '../../protocol.ts'
import { attempt } from '../party/notices.ts'
import { type Character, isConnected } from '../party/party.ts'
import { PacketList } from './PacketList.tsx'
import {
  besides,
  clearPackets,
  headerOf,
  sameRule,
  setLogging,
  useLogging,
  usePacketCapture,
  usePacketLog,
  withRule,
  withoutRule,
} from './packets.ts'
import styles from './packets.module.css'

const DIRECTIONS: { direction: PacketDirection; label: string; arrow: string }[] = [
  { direction: 'sent', label: 'Sent', arrow: '↑' },
  { direction: 'received', label: 'Received', arrow: '↓' },
]

const arrowOf = (direction: PacketDirection) => (direction === 'sent' ? '↑' : '↓')

/** Headers typed as a list: separated by spaces or commas. */
const parseHeaders = (text: string) => new Set(text.split(/[\s,]+/).filter(Boolean))

/**
 * A dot next to the Packets tab's label while packets are logged. It is also what keeps
 * them coming while another tab of the character's page is open.
 */
export function LoggingMark({ character }: { character: Character }) {
  usePacketCapture(character)
  return useLogging(character.client.id) && isConnected(character) ? <i className={styles.mark} title="Logging packets" /> : null
}

/** A list of blocked packets, and how to change it: one rule at a time, to the list as it is by then. */
interface Rules {
  /** `undefined` until it is known. */
  rules: PacketRule[] | undefined
  block: (rule: PacketRule) => void
  unblock: (rule: PacketRule) => void
}

/** The packets config's list, changed by changing the config as it is by then. */
interface ConfigRules {
  rules: PacketRule[]
  change: (apply: (rules: PacketRule[]) => PacketRule[]) => void
}

/**
 * The packets a client drops for its session, apart from what a packets config drops.
 * The runtime makes each change (a rule added or taken away) to the rules as they are
 * when it gets there, so neither a quick second change nor what a tool put there
 * meanwhile is undone by it. The list is read when the tab opens and again whenever
 * `readAgain` changes, unless a change is on its way: the answer to the last one says
 * what is so.
 */
function useSessionRules(clientId: string, readAgain: string): Rules {
  const [rules, setRules] = useState<PacketRule[]>()
  /** How many changes are on their way. */
  const pending = useRef(0)

  useEffect(() => {
    if (pending.current > 0) return
    let stale = false
    commands.sessionPackets(clientId).then(
      (now) => !stale && pending.current === 0 && setRules(now),
      () => undefined,
    )
    return () => {
      stale = true
    }
  }, [clientId, readAgain])

  const send = (change: { block?: PacketRule[]; unblock?: PacketRule[] }, guess: (rules: PacketRule[]) => PacketRule[]) => {
    // Shown at once; the answer says what came of it.
    setRules((now) => now && guess(now))
    pending.current += 1
    void attempt(clientId, () => commands.changeSessionPackets(clientId, change)).then((told) => {
      pending.current -= 1
      if (pending.current > 0) return
      if (told) setRules(told)
      // It failed (the character's notice says why): read what is so instead.
      else
        commands.sessionPackets(clientId).then(
          (now) => pending.current === 0 && setRules(now),
          () => undefined,
        )
    })
  }
  return {
    rules,
    block: (rule) => send({ block: [rule] }, (now) => withRule(now, rule)),
    unblock: (rule) => send({ unblock: [rule] }, (now) => withoutRule(now, rule)),
  }
}

interface Props {
  character: Character
  /**
   * The blocked packets of the packets config the character plays, if it plays one. New
   * blocks go there then; without a config, to the client's session.
   */
  config?: ConfigRules
}

/**
 * The packet logger of one character: watch the traffic between its game client and the
 * server, drop parts of it, and add to it. Packets are only streamed while logging is on
 * and the character's page is open.
 */
export function PacketsTab({ character, config }: Props) {
  const [follow, setFollow] = useState(true)
  const [hiddenDirections, setHiddenDirections] = useState<ReadonlySet<PacketDirection>>(new Set())
  const [query, setQuery] = useState('')
  const [headerMode, setHeaderMode] = useState<'hide' | 'only'>('hide')
  const [headerText, setHeaderText] = useState('')
  const [selectedSeq, setSelectedSeq] = useState<number>()

  const clientId = character.client.id
  const log = usePacketLog(clientId)
  const logging = useLogging(clientId)

  const headers = useMemo(() => parseHeaders(headerText), [headerText])
  const shown = useMemo(() => {
    const needle = query.trim().toLowerCase()
    return log.packets.filter((packet) => {
      if (hiddenDirections.has(packet.direction)) return false
      if (headers.size > 0 && headers.has(headerOf(packet.text)) !== (headerMode === 'only')) return false
      return !needle || packet.text.toLowerCase().includes(needle)
    })
  }, [log.packets, hiddenDirections, headers, headerMode, query])
  const selected = shown.find((packet) => packet.seq === selectedSeq)

  // What the client drops is the config's blocks and the session's own, side by side:
  // each is shown, and each can be lifted, whichever adds the next one.
  const inForce = character.client.blockedPackets ?? []
  // Read again when what the client drops changed, and when the config's list did: a rule
  // that leaves the config may still be the session's (a tool can have put it there too).
  const session = useSessionRules(clientId, JSON.stringify([inForce, config?.rules]))
  const configRules: Rules | undefined = config && {
    rules: config.rules,
    block: (rule) => config.change((rules) => withRule(rules, rule)),
    unblock: (rule) => config.change((rules) => withoutRule(rules, rule)),
  }
  const block = (configRules ?? session).block
  const others = besides(inForce, config?.rules ?? [], session.rules ?? [])
  /** Whether packets like this one are dropped already. */
  const dropped = (rule: PacketRule) => [...inForce, ...(config?.rules ?? []), ...(session.rules ?? [])].some((r) => sameRule(r, rule))

  const toggleDirection = (direction: PacketDirection) =>
    setHiddenDirections((current) => {
      const next = new Set(current)
      if (!next.delete(direction)) next.add(direction)
      return next
    })

  /** Adds a header to the hide list (switching to it if the filter showed "only" some). */
  const hideHeader = (header: string) => {
    setHeaderText(headerMode === 'hide' ? [...headers, header].join(' ') : header)
    setHeaderMode('hide')
  }

  return (
    <div className={styles.logger}>
      <Toolbar
        end={
          <>
            <Search value={query} onChange={setQuery} placeholder="Find in packets" />
            <Button onClick={() => clearPackets(clientId)} disabled={log.packets.length === 0}>
              Clear
            </Button>
          </>
        }
      >
        <Button tone={logging ? 'stop' : 'go'} onClick={() => setLogging(clientId, !logging)}>
          {logging ? 'Stop logging' : 'Start logging'}
        </Button>
        <Divider />
        <div className="chips" role="group" aria-label="Directions shown">
          {DIRECTIONS.map(({ direction, label, arrow }) => (
            <Chip key={direction} pressed={!hiddenDirections.has(direction)} onClick={() => toggleDirection(direction)}>
              {arrow} {label}
              <span>{log.packets.filter((packet) => packet.direction === direction).length}</span>
            </Chip>
          ))}
        </div>
      </Toolbar>

      <div className={styles.columns}>
        <div className={styles.main}>
          <div className={styles.log}>
            <div className={styles.bar}>
              <Segmented
                label="Header filter"
                value={headerMode}
                onChange={setHeaderMode}
                options={[
                  { value: 'hide', label: 'Hide' },
                  { value: 'only', label: 'Only' },
                ]}
              />
              <Field
                grow
                value={headerText}
                onChange={(e) => setHeaderText(e.target.value)}
                placeholder="Headers, e.g. mv stat cond"
                aria-label={headerMode === 'hide' ? 'Headers to hide' : 'Headers to show'}
              />
              <span className={styles.count}>
                {shown.length === log.packets.length ? `${shown.length}` : `${shown.length} of ${log.packets.length}`} packets
                {log.lost > 0 && `, ${log.lost} lost`}
              </span>
              {!follow && (
                <Chip pressed onClick={() => setFollow(true)}>
                  Jump to latest
                </Chip>
              )}
            </div>
            {shown.length === 0 ? (
              <div className={`${styles.view} ${styles.nothing}`}>
                {log.packets.length > 0
                  ? 'No packet matches the filters.'
                  : logging
                    ? 'Waiting for packets…'
                    : 'Logging is off. Start logging to see packets as they pass.'}
              </div>
            ) : (
              <PacketList
                packets={shown}
                selected={selected?.seq}
                onSelect={(packet) => setSelectedSeq(packet.seq === selectedSeq ? undefined : packet.seq)}
                follow={follow}
                onFollow={setFollow}
              />
            )}
            {selected && (
              <PacketDetails
                packet={selected}
                blocked={dropped({ direction: selected.direction, header: headerOf(selected.text) })}
                onBlock={() => block({ direction: selected.direction, header: headerOf(selected.text) })}
                onHide={() => hideHeader(headerOf(selected.text))}
              />
            )}
          </div>

          <Sender onSend={(direction, text) => void attempt(clientId, () => commands.sendPacket(clientId, direction, text))} />
        </div>

        <Blocker config={configRules} session={session} others={others} onBlock={block} />
      </div>
    </div>
  )
}

interface DetailsProps {
  packet: Packet
  /** Whether a rule already drops packets like this one. */
  blocked: boolean
  onBlock: () => void
  onHide: () => void
}

/** The selected packet in full, with what can be done about its kind. */
function PacketDetails({ packet, blocked, onBlock, onHide }: DetailsProps) {
  const [copied, setCopied] = useState(false)
  useEffect(() => setCopied(false), [packet.seq])

  const copy = () => navigator.clipboard.writeText(packet.text).then(() => setCopied(true))
  const header = headerOf(packet.text)
  return (
    <div className={styles.detail}>
      <p>{packet.text}</p>
      <div className={styles.actions}>
        <Chip onClick={copy}>{copied ? 'Copied' : 'Copy'}</Chip>
        <Chip onClick={onHide}>
          Hide <code>{header}</code>
        </Chip>
        <Chip onClick={onBlock} disabled={blocked}>
          {blocked ? 'Blocked' : 'Block'} {arrowOf(packet.direction)} <code>{header}</code>
        </Chip>
      </div>
    </div>
  )
}

/** Adds a packet to the traffic, in either direction. */
function Sender({ onSend }: { onSend: (direction: PacketDirection, text: string) => void }) {
  const [direction, setDirection] = useState<PacketDirection>('sent')
  const [text, setText] = useState('')

  const submit = (e: FormEvent) => {
    e.preventDefault()
    const packet = text.trim()
    if (packet) onSend(direction, packet)
  }

  return (
    <form className={styles.send} onSubmit={submit}>
      <Select aria-label="Where the packet goes" value={direction} onChange={(e) => setDirection(e.target.value as PacketDirection)}>
        <option value="sent">↑ Send to server</option>
        <option value="received">↓ Receive in game</option>
      </Select>
      <Field
        grow
        mono
        value={text}
        onChange={(e) => setText(e.target.value)}
        placeholder={
          direction === 'sent' ? 'A packet to send as the game, e.g. say hello' : 'A packet for the game to handle as if the server sent it'
        }
        aria-label="Packet"
      />
      <Button type="submit" tone="line" disabled={!text.trim()}>
        Send
      </Button>
    </form>
  )
}

interface BlockerProps {
  /** The packets config's blocks, if the character plays one: new ones go there. */
  config: Rules | undefined
  /** The client's own blocks, until its session ends: new ones go there without a config. */
  session: Rules
  /** What the client drops besides: the config of the character that was last in the game, on the login screen. */
  others: PacketRule[]
  onBlock: (rule: PacketRule) => void
}

/** The packets the game client is not allowed to send, or never gets to see, by whose they are. */
function Blocker({ config, session, others, onBlock }: BlockerProps) {
  const [direction, setDirection] = useState<PacketDirection>('received')
  const [header, setHeader] = useState('')

  const submit = (e: FormEvent) => {
    e.preventDefault()
    const word = header.trim()
    if (!word) return
    onBlock({ direction, header: word })
    setHeader('')
  }

  return (
    <aside className={styles.blocker} aria-label="Blocked packets">
      <h2>Blocked packets</h2>
      <p>
        A blocked packet is dropped inside the game client: a sent one never leaves, a received one is never handled.{' '}
        {config
          ? 'New blocks go into the packets config, for every character that plays it.'
          : 'New blocks end when the game or NosVibeBOT closes; a packets config keeps them.'}
      </p>
      <form className={styles.blockForm} onSubmit={submit}>
        <Select aria-label="Direction to block" value={direction} onChange={(e) => setDirection(e.target.value as PacketDirection)}>
          <option value="received">↓ Received</option>
          <option value="sent">↑ Sent</option>
        </Select>
        <Field
          grow
          mono
          value={header}
          onChange={(e) => setHeader(e.target.value.replace(/\s/g, ''))}
          placeholder="Header"
          aria-label="Header to block"
        />
        <Button type="submit" tone="line" disabled={!header.trim()}>
          Block
        </Button>
      </form>
      {config && <RuleList title="In the packets config" rules={config.rules} onUnblock={config.unblock} />}
      {/* With a config, the session's own are shown only if there are some: they are dropped all the same. */}
      {(!config || (session.rules?.length ?? 0) > 0) && (
        <RuleList title="For this session" rules={session.rules} onUnblock={session.unblock} />
      )}
      {others.length > 0 && <RuleList title="By the config of the character last in the game" rules={others} />}
    </aside>
  )
}

/** One list of blocked packets; each can be lifted, if `onUnblock` says how. */
function RuleList({ title, rules, onUnblock }: { title: string; rules: PacketRule[] | undefined; onUnblock?: (rule: PacketRule) => void }) {
  return (
    <section className={styles.group} aria-label={title}>
      <h3>{title}</h3>
      {!rules ? (
        <p>Reading what is blocked…</p>
      ) : rules.length === 0 ? (
        <p>Nothing is blocked.</p>
      ) : (
        <ul className={styles.rules}>
          {rules.map((rule) => (
            <li key={`${rule.direction} ${rule.header}`}>
              <span data-direction={rule.direction}>{arrowOf(rule.direction)}</span>
              <code>{rule.header}</code>
              {onUnblock && (
                <IconButton label={`Stop blocking ${rule.header}`} onClick={() => onUnblock(rule)}>
                  <Icon name="x" />
                </IconButton>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}
