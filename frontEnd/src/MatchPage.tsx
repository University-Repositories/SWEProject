import { useCallback, useEffect, useState } from 'react'
import { Link, useNavigate, useParams } from 'react-router-dom'
import { ApiRequestError } from './api/auth'
import type { MatchPlayer } from './api/generated/MatchPlayer'
import type { MatchState } from './api/generated/MatchState'
import type { ReportStatus } from './api/generated/ReportStatus'
import { cancelMatch, createMatch, getMatch, submitMatchMove } from './api/matches'
import { listMyReports } from './api/reports'
import { AppHeader } from './components/AppHeader'
import { ChainView, CreditUsesPanel } from './components/ChainView'
import { MovePicker } from './components/MovePicker'
import { errorMessage, isUnauthenticated, rejectionMessage } from './lib/messages'
import { reportsByCredit } from './lib/reports'
import { useSession } from './lib/useSession'
import './game.css'

const POLL_MS = 1000
const STARTING_LIVES = 3

function MatchPage() {
  const { id = '' } = useParams()
  const navigate = useNavigate()
  const { user, signIn } = useSession()
  const [match, setMatch] = useState<MatchState | null>(null)
  const [offset, setOffset] = useState(0)
  const [now, setNow] = useState(() => Date.now())
  const [loadError, setLoadError] = useState('')
  // The "Linked!" message belongs to one turn, and errors from Cancel or New match are kept apart.
  const [moveNotice, setMoveNotice] = useState<{ text: string; turn: number } | null>(null)
  const [actionError, setActionError] = useState('')
  const [busy, setBusy] = useState(false)
  const [copied, setCopied] = useState(false)
  const [reports, setReports] = useState<Record<string, ReportStatus>>({})

  // Keeps the newest state when a poll and a move answer cross on the way back.
  const apply = useCallback((state: MatchState) => {
    setOffset(Date.parse(state.serverTime) - Date.now())
    setMatch((shown) => (shown && shown.id === state.id && shown.version > state.version ? shown : state))
  }, [])

  useEffect(() => {
    if (!user) return
    let cancelled = false
    let timer: number | undefined
    async function poll() {
      try {
        const state = await getMatch(id)
        if (cancelled) return
        apply(state)
        setLoadError('')
        if (state.status === 'ended') return
      } catch (error) {
        if (cancelled) return
        if (isUnauthenticated(error)) {
          signIn()
          return
        }
        if (error instanceof ApiRequestError && (error.status === 404 || error.status === 400)) {
          setLoadError("This match doesn't exist, or you're not one of its players.")
          return
        }
        setLoadError('Lost touch with the server. Retrying…')
      }
      timer = window.setTimeout(() => void poll(), POLL_MS)
    }
    void poll()
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
  }, [id, user, signIn, apply])

  useEffect(() => {
    const ticker = window.setInterval(() => setNow(Date.now()), 250)
    return () => window.clearInterval(ticker)
  }, [])

  useEffect(() => {
    if (!user) return
    let cancelled = false
    listMyReports()
      .then((list) => {
        if (!cancelled) setReports(reportsByCredit(list))
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [user])

  if (!match || !user) {
    return (
      <div className="app-shell">
        <AppHeader user={user} />
        <main className="page">
          {loadError && !match ? (
            <div className="panel empty-state">
              <p role="alert">{loadError}</p>
              <Link className="button" to="/">
                Back to home
              </Link>
            </div>
          ) : (
            <p className="muted" role="status">
              Loading the match…
            </p>
          )}
        </main>
      </div>
    )
  }

  const state = match
  const me = state.players.find((player) => player.userId === user.id)
  const opponent = state.players.find((player) => player.userId !== user.id)
  const myTurn = state.status === 'active' && me?.isTurn === true
  const previous = state.links.length > 0 ? state.links[state.links.length - 1].recording : state.opening
  const playedIds = new Set([state.opening.id, ...state.links.map((link) => link.recording.id)])
  const creditUses = Object.fromEntries(state.creditUses.map((use) => [use.credit.creditId, use.used]))
  const secondsLeft =
    state.turnEndsAt === null
      ? null
      : Math.max(0, Math.ceil((Date.parse(state.turnEndsAt) - (now + offset)) / 1000))

  async function handleSubmit(recordingId: string, creditId: string): Promise<string | null> {
    setMoveNotice(null)
    try {
      const result = await submitMatchMove(state.id, state.turnNumber, recordingId, creditId)
      apply(result.state)
      if (result.rejection) return rejectionMessage(result.rejection.code, previous.title)
      setMoveNotice({ text: 'Linked! Now it’s their turn.', turn: result.state.turnNumber })
      return null
    } catch (error) {
      if (isUnauthenticated(error)) signIn()
      getMatch(state.id).then(apply).catch(() => {})
      return errorMessage(error)
    }
  }

  async function handleCancel() {
    if (busy) return
    setBusy(true)
    try {
      await cancelMatch(state.id)
      navigate('/')
    } catch (error) {
      setActionError(errorMessage(error))
    } finally {
      setBusy(false)
    }
  }

  async function handleRematch() {
    if (busy) return
    setBusy(true)
    try {
      const created = await createMatch()
      navigate(`/match/${created.id}`)
    } catch (error) {
      setActionError(errorMessage(error))
    } finally {
      setBusy(false)
    }
  }

  async function copyCode(code: string) {
    try {
      await navigator.clipboard.writeText(code)
      setCopied(true)
      window.setTimeout(() => setCopied(false), 1500)
    } catch {
      setCopied(false)
    }
  }

  if (state.status === 'waiting') {
    return (
      <div className="app-shell">
        <AppHeader user={user} />
        <main className="page page--narrow">
          <section className="panel invite-panel" aria-labelledby="invite-title">
            <p className="eyebrow">Private match</p>
            <h1 id="invite-title">Waiting for an opponent</h1>
            <p className="muted">Send this code to a friend. They join from the home screen with “Join match”.</p>
            <p className="invite-code" aria-label={`Invite code ${state.inviteCode ?? ''}`}>
              {state.inviteCode}
            </p>
            <div className="result-actions">
              {state.inviteCode && (
                <button className="button" type="button" onClick={() => void copyCode(state.inviteCode ?? '')}>
                  {copied ? 'Copied' : 'Copy code'}
                </button>
              )}
              <button className="button button--ghost" type="button" disabled={busy} onClick={() => void handleCancel()}>
                Cancel match
              </button>
            </div>
            <p className="waiting-dots" role="status">
              Waiting for them to join
            </p>
            {actionError && (
              <p className="form-error" role="alert">
                {actionError}
              </p>
            )}
          </section>
        </main>
      </div>
    )
  }

  const winner = state.players.find((player) => player.userId === state.winnerUserId)
  const ended = state.status === 'ended'
  const lowTime = secondsLeft !== null && secondsLeft <= 10

  return (
    <div className="app-shell">
      <AppHeader user={user} />
      <main className="page">
        <section className="scoreboard" aria-label="Players">
          {state.players.map((player) => (
            <PlayerCard key={player.userId} player={player} isMe={player.userId === user.id} ended={ended} />
          ))}
        </section>

        {ended ? (
          <section className="result-banner" aria-live="polite">
            <p className="result-title">
              {winner ? (winner.userId === user.id ? 'You won!' : `${winner.username} won`) : 'Match over'}
            </p>
            <p className="muted">
              The chain reached {state.links.length} {state.links.length === 1 ? 'link' : 'links'}.
            </p>
            <div className="result-actions">
              <button className="button" type="button" disabled={busy} onClick={() => void handleRematch()}>
                New match
              </button>
              <Link className="button button--ghost" to="/">
                Home
              </Link>
            </div>
            {actionError && (
              <p className="form-error" role="alert">
                {actionError}
              </p>
            )}
          </section>
        ) : (
          <section className={`turn-bar${myTurn ? ' turn-bar--mine' : ''}`} aria-live="polite">
            <span className="turn-label">
              {myTurn ? 'Your turn' : `${opponent?.username ?? 'Opponent'}'s turn`} · turn {state.turnNumber}
            </span>
            <span className={`turn-timer${lowTime ? ' turn-timer--low' : ''}`}>
              {secondsLeft === null ? '' : `${secondsLeft}s left`}
            </span>
          </section>
        )}

        {!ended && moveNotice?.turn === state.turnNumber && (
          <p className="notice" role="status">
            {moveNotice.text}
          </p>
        )}
        {loadError && (
          <p className="form-error" role="alert">
            {loadError}
          </p>
        )}

        <div className="game-grid">
          {!ended && (
            <section className="panel panel--picker" aria-labelledby="next-link-title">
              <h2 id="next-link-title">Next link</h2>
              {myTurn ? (
                <MovePicker
                  key={state.turnNumber}
                  previous={previous}
                  playedIds={playedIds}
                  creditUses={creditUses}
                  onSubmit={handleSubmit}
                  onUnauthorized={signIn}
                />
              ) : (
                <p className="picker-waiting">
                  Waiting for {opponent?.username ?? 'your opponent'} to link a song to “{previous.title}”. A turn
                  that runs out costs that player a life.
                </p>
              )}
            </section>
          )}
          <section className="panel panel--chain" aria-labelledby="chain-title">
            <h2 id="chain-title">The chain</h2>
            <ChainView
              opening={state.opening}
              links={state.links}
              reports={reports}
              onReported={(creditId, status) => setReports((all) => ({ ...all, [creditId]: status }))}
            />
          </section>
          <section className="panel panel--uses" aria-labelledby="uses-title">
            <h2 id="uses-title">Credit uses</h2>
            <CreditUsesPanel uses={state.creditUses} />
          </section>
        </div>
      </main>
    </div>
  )
}

function PlayerCard({ player, isMe, ended }: { player: MatchPlayer; isMe: boolean; ended: boolean }) {
  return (
    <div className={`player-card${player.isTurn && !ended ? ' player-card--turn' : ''}`}>
      <span className="player-name">
        {player.username}
        {isMe && <span className="player-you">you</span>}
      </span>
      <span className="lives" aria-label={`${player.lives} of ${STARTING_LIVES} lives`}>
        {Array.from({ length: STARTING_LIVES }, (_, index) => (
          <span key={index} className={index < player.lives ? 'life life--on' : 'life'} aria-hidden="true">
            {index < player.lives ? '♥' : '♡'}
          </span>
        ))}
        <span className="lives-count">{player.lives} left</span>
      </span>
      {player.isTurn && !ended && <span className="badge">TURN</span>}
    </div>
  )
}

export default MatchPage
