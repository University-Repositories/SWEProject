import { useEffect, useState, type FormEvent } from 'react'
import { Link, useParams } from 'react-router-dom'
import { ApiRequestError } from './api/auth'
import type { GameSummary } from './api/generated/GameSummary'
import type { Profile } from './api/generated/Profile'
import type { Report } from './api/generated/Report'
import { getHistory, getProfile, HISTORY_PAGE, updateProfile } from './api/profiles'
import { listMyReports } from './api/reports'
import { AppHeader } from './components/AppHeader'
import { errorMessage, isUnauthenticated } from './lib/messages'
import { useSession } from './lib/useSession'
import './game.css'

function ProfilePage() {
  const { username = '' } = useParams()
  const { user, signIn } = useSession()
  const [profile, setProfile] = useState<Profile | null>(null)
  const [loadError, setLoadError] = useState('')
  const [history, setHistory] = useState<GameSummary[]>([])
  const [hasMore, setHasMore] = useState(false)
  const [historyError, setHistoryError] = useState('')
  const [loadingMore, setLoadingMore] = useState(false)
  const [reports, setReports] = useState<Report[] | null>(null)
  const [displayName, setDisplayName] = useState('')
  const [bio, setBio] = useState('')
  const [saving, setSaving] = useState(false)
  const [formMessage, setFormMessage] = useState('')
  const [formError, setFormError] = useState('')

  const isMe = user !== null && profile !== null && user.username === profile.username

  useEffect(() => {
    if (!user) return
    let cancelled = false
    setProfile(null)
    setLoadError('')
    getProfile(username)
      .then((loaded) => {
        if (cancelled) return
        setProfile(loaded)
        setDisplayName(loaded.displayName ?? loaded.username)
        setBio(loaded.bio ?? '')
      })
      .catch((error: unknown) => {
        if (cancelled) return
        if (isUnauthenticated(error)) signIn()
        else if (error instanceof ApiRequestError && error.status === 404) setLoadError(`No player is called “${username}”.`)
        else setLoadError(errorMessage(error))
      })
    getHistory(username)
      .then((page) => {
        if (cancelled) return
        setHistory(page)
        setHasMore(page.length === HISTORY_PAGE)
      })
      .catch((error: unknown) => {
        if (!cancelled) setHistoryError(errorMessage(error))
      })
    return () => {
      cancelled = true
    }
  }, [username, user, signIn])

  useEffect(() => {
    if (!isMe) return
    let cancelled = false
    listMyReports()
      .then((list) => {
        if (!cancelled) setReports(list)
      })
      .catch(() => {
        if (!cancelled) setReports([])
      })
    return () => {
      cancelled = true
    }
  }, [isMe])

  async function loadMore() {
    const last = history[history.length - 1]
    if (!last?.endedAt || loadingMore) return
    setLoadingMore(true)
    try {
      const page = await getHistory(username, last.endedAt)
      setHistory((shown) => [...shown, ...page.filter((game) => !shown.some((s) => s.id === game.id))])
      setHasMore(page.length === HISTORY_PAGE)
    } catch (error) {
      setHistoryError(errorMessage(error))
    } finally {
      setLoadingMore(false)
    }
  }

  async function handleSave(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (saving) return
    setSaving(true)
    setFormMessage('')
    setFormError('')
    try {
      const saved = await updateProfile(displayName.trim(), bio)
      setProfile(saved)
      setFormMessage('Saved.')
    } catch (error) {
      setFormError(errorMessage(error))
    } finally {
      setSaving(false)
    }
  }

  if (!profile) {
    return (
      <div className="app-shell">
        <AppHeader user={user} />
        <main className="page page--narrow">
          {loadError ? (
            <div className="panel empty-state">
              <p role="alert">{loadError}</p>
              <Link className="button" to="/">
                Back to home
              </Link>
            </div>
          ) : (
            <p className="muted" role="status">
              Loading profile…
            </p>
          )}
        </main>
      </div>
    )
  }

  const { record } = profile

  return (
    <div className="app-shell">
      <AppHeader user={user} />
      <main className="page page--narrow">
        <section className="panel profile-card" aria-labelledby="profile-name">
          <div className="avatar" aria-hidden="true">
            {(profile.displayName ?? profile.username).slice(0, 1).toUpperCase()}
          </div>
          <div>
            <h1 id="profile-name">{profile.displayName ?? profile.username}</h1>
            <p className="muted">@{profile.username}</p>
            {profile.bio && <p className="profile-bio">{profile.bio}</p>}
          </div>
        </section>

        <section className="stats" aria-label="Record">
          <div className="stat">
            <span className="stat-number">{record.bestSoloChain}</span>
            <span className="stat-name">Best solo chain</span>
          </div>
          <div className="stat">
            <span className="stat-number">{record.matchesWon}</span>
            <span className="stat-name">Matches won</span>
          </div>
          <div className="stat">
            <span className="stat-number">{record.matchesLost}</span>
            <span className="stat-name">Matches lost</span>
          </div>
        </section>

        {isMe && (
          <section className="panel" aria-labelledby="edit-title">
            <h2 id="edit-title">Edit profile</h2>
            <form className="stack-form" onSubmit={(event) => void handleSave(event)}>
              <label htmlFor="display-name">Display name</label>
              <input
                id="display-name"
                type="text"
                maxLength={30}
                value={displayName}
                onChange={(event) => setDisplayName(event.target.value)}
              />
              <label htmlFor="bio">
                Bio <span className="muted">({160 - bio.length} left)</span>
              </label>
              <textarea id="bio" rows={3} maxLength={160} value={bio} onChange={(event) => setBio(event.target.value)} />
              {formError && (
                <p className="form-error" role="alert">
                  {formError}
                </p>
              )}
              {formMessage && (
                <p className="notice" role="status">
                  {formMessage}
                </p>
              )}
              <div>
                <button className="button" type="submit" disabled={saving}>
                  {saving ? 'Saving…' : 'Save profile'}
                </button>
              </div>
            </form>
          </section>
        )}

        <section className="panel" aria-labelledby="history-title">
          <h2 id="history-title">History</h2>
          {historyError && (
            <p className="form-error" role="alert">
              {historyError}
            </p>
          )}
          {history.length === 0 && !historyError ? (
            <p className="muted">No finished games yet.</p>
          ) : (
            <ul className="history-list">
              {history.map((game) => (
                <HistoryRow key={game.id} game={game} />
              ))}
            </ul>
          )}
          {hasMore && (
            <button className="button button--ghost" type="button" disabled={loadingMore} onClick={() => void loadMore()}>
              {loadingMore ? 'Loading…' : 'Load more'}
            </button>
          )}
        </section>

        {isMe && (
          <section className="panel" aria-labelledby="reports-title">
            <h2 id="reports-title">Your reports</h2>
            {reports === null ? (
              <p className="muted" role="status">
                Loading reports…
              </p>
            ) : reports.length === 0 ? (
              <p className="muted">You haven't reported any credits.</p>
            ) : (
              <ul className="history-list">
                {reports.map((report) => (
                  <li className="history-row" key={report.id}>
                    <span className={`badge${report.status === 'resolved' ? ' badge--done' : ''}`}>
                      {report.status === 'open' ? 'WAITING FOR REVIEW' : 'REVIEWED'}
                    </span>
                    <span className="history-main">{report.explanation}</span>
                    <span className="history-date">{new Date(report.createdAt).toLocaleDateString()}</span>
                  </li>
                ))}
              </ul>
            )}
          </section>
        )}
      </main>
    </div>
  )
}

function HistoryRow({ game }: { game: GameSummary }) {
  const when = game.endedAt ? new Date(game.endedAt).toLocaleString() : ''
  if (game.mode === 'solo') {
    const links = game.acceptedLinks ?? 0
    return (
      <li className="history-row">
        <span className="badge">SOLO</span>
        <Link className="history-main" to={`/solo/${game.id}`}>
          {links} {links === 1 ? 'link' : 'links'}
        </Link>
        <span className="history-date">{when}</span>
      </li>
    )
  }
  const result = game.opponentUsername === null ? 'Cancelled' : game.won === true ? 'Won' : game.won === false ? 'Lost' : 'Ended'
  return (
    <li className="history-row">
      <span className={`badge${game.won ? ' badge--win' : ''}`}>{result.toUpperCase()}</span>
      {game.opponentUsername === null ? (
        <span className="history-main">Match cancelled before anyone joined</span>
      ) : (
        <span className="history-main">
          vs{' '}
          <Link to={`/profile/${encodeURIComponent(game.opponentUsername)}`}>{game.opponentUsername}</Link>
          <span className="muted"> · </span>
          <Link to={`/match/${game.id}`}>see the chain</Link>
        </span>
      )}
      <span className="history-date">{when}</span>
    </li>
  )
}

export default ProfilePage
