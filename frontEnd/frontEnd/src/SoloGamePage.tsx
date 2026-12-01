import { useEffect, useState } from 'react'
import { Link, useNavigate, useParams } from 'react-router-dom'
import { ApiRequestError } from './api/auth'
import { endGame, getGame, startGame, submitMove } from './api/games'
import type { GameState } from './api/generated/GameState'
import type { ReportStatus } from './api/generated/ReportStatus'
import { listMyReports } from './api/reports'
import { AppHeader } from './components/AppHeader'
import { ChainView, CreditUsesPanel } from './components/ChainView'
import { MovePicker } from './components/MovePicker'
import { errorMessage, isUnauthenticated, rejectionMessage } from './lib/messages'
import { reportsByCredit } from './lib/reports'
import { useSession } from './lib/useSession'
import './game.css'

function SoloGamePage() {
  const { id = '' } = useParams()
  const navigate = useNavigate()
  const { user, signIn } = useSession()
  const [game, setGame] = useState<GameState | null>(null)
  const [loadError, setLoadError] = useState('')
  const [notice, setNotice] = useState('')
  const [busy, setBusy] = useState(false)
  const [reports, setReports] = useState<Record<string, ReportStatus>>({})

  useEffect(() => {
    if (!user) return
    let cancelled = false
    setGame(null)
    setLoadError('')
    getGame(id)
      .then((loaded) => {
        if (!cancelled) setGame(loaded)
      })
      .catch((error: unknown) => {
        if (cancelled) return
        if (isUnauthenticated(error)) {
          signIn()
        } else if (error instanceof ApiRequestError && (error.status === 404 || error.status === 400)) {
          setLoadError('This game does not exist, or it belongs to someone else.')
        } else {
          setLoadError(errorMessage(error))
        }
      })
    listMyReports()
      .then((list) => {
        if (!cancelled) setReports(reportsByCredit(list))
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [id, user, signIn])

  if (!game) {
    return (
      <div className="app-shell">
        <AppHeader user={user} />
        <main className="page">
          {loadError ? (
            <div className="panel empty-state">
              <p role="alert">{loadError}</p>
              <Link className="button" to="/">
                Back to home
              </Link>
            </div>
          ) : (
            <p className="muted" role="status">
              Loading your game…
            </p>
          )}
        </main>
      </div>
    )
  }

  const current = game
  const previous = current.links.length > 0 ? current.links[current.links.length - 1].recording : current.opening
  const playedIds = new Set([current.opening.id, ...current.links.map((link) => link.recording.id)])
  const creditUses = Object.fromEntries(current.creditUses.map((use) => [use.credit.creditId, use.used]))
  const ended = current.status === 'ended'

  async function handleSubmit(recordingId: string, creditId: string): Promise<string | null> {
    setNotice('')
    try {
      const result = await submitMove(current.id, recordingId, creditId)
      setGame(result.game)
      if (result.rejection) return rejectionMessage(result.rejection.code, previous.title)
      setNotice('Linked!')
      return null
    } catch (error) {
      if (isUnauthenticated(error)) signIn()
      getGame(current.id).then(setGame).catch(() => {})
      return errorMessage(error)
    }
  }

  async function handleEnd() {
    if (busy) return
    setBusy(true)
    try {
      setGame(await endGame(current.id))
      setNotice('')
    } catch (error) {
      setNotice(errorMessage(error))
      getGame(current.id).then(setGame).catch(() => {})
    } finally {
      setBusy(false)
    }
  }

  async function handleNewGame() {
    if (busy) return
    setBusy(true)
    try {
      const started = await startGame()
      navigate(`/solo/${started.id}`)
    } catch (error) {
      setNotice(errorMessage(error))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="app-shell">
      <AppHeader user={user} />
      <main className="page">
        <div className="page-heading">
          <div>
            <p className="eyebrow">Solo run</p>
            <h1>{ended ? 'Run over' : 'Keep the chain going'}</h1>
          </div>
          <div className="score-chip" aria-label={`${current.acceptedLinks} links`}>
            <span className="score-number">{current.acceptedLinks}</span>
            <span className="score-label">{current.acceptedLinks === 1 ? 'link' : 'links'}</span>
          </div>
        </div>

        {ended ? (
          <section className="result-banner" aria-live="polite">
            <p className="result-title">
              Final chain: {current.acceptedLinks} {current.acceptedLinks === 1 ? 'link' : 'links'}
            </p>
            <div className="result-actions">
              <button className="button" type="button" disabled={busy} onClick={() => void handleNewGame()}>
                Start a new run
              </button>
              <Link className="button button--ghost" to="/">
                Home
              </Link>
            </div>
          </section>
        ) : (
          notice && (
            <p className="notice" role="status">
              {notice}
            </p>
          )
        )}

        <div className="game-grid">
          {!ended && (
            <section className="panel panel--picker" aria-labelledby="next-link-title">
              <h2 id="next-link-title">Next link</h2>
              <MovePicker
                key={current.links.length}
                previous={previous}
                playedIds={playedIds}
                creditUses={creditUses}
                onSubmit={handleSubmit}
                onUnauthorized={signIn}
              />
              <div className="panel-footer">
                <button
                  className="button button--ghost"
                  type="button"
                  disabled={busy}
                  onClick={() => void handleEnd()}
                >
                  End run
                </button>
              </div>
            </section>
          )}
          <section className="panel panel--chain" aria-labelledby="chain-title">
            <h2 id="chain-title">The chain</h2>
            <ChainView
              opening={current.opening}
              links={current.links}
              reports={reports}
              onReported={(creditId, status) => setReports((all) => ({ ...all, [creditId]: status }))}
            />
          </section>
          <section className="panel panel--uses" aria-labelledby="uses-title">
            <h2 id="uses-title">Credit uses</h2>
            <CreditUsesPanel uses={current.creditUses} />
          </section>
        </div>
      </main>
    </div>
  )
}

export default SoloGamePage
