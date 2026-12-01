import { useEffect, useState, type FormEvent } from 'react'
import { Link, useLocation, useNavigate } from 'react-router-dom'
import { describeAuthError, getCurrentUser, login, logout, register } from './api/auth'
import { startGame } from './api/games'
import type { MatchState } from './api/generated/MatchState'
import type { ProfileRecord } from './api/generated/ProfileRecord'
import type { User } from './api/generated/User'
import { createMatch, getCurrentMatch, joinMatch } from './api/matches'
import { getProfile } from './api/profiles'
import { errorMessage } from './lib/messages'
import './Home.css'

function Home() {
  const navigate = useNavigate()
  const location = useLocation()
  const askedToSignIn = (location.state as { signIn?: boolean } | null)?.signIn === true
  const [isSignInOpen, setIsSignInOpen] = useState(false)
  const [lobbyCode, setLobbyCode] = useState('')
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [user, setUser] = useState<User | null>(null)
  const [authError, setAuthError] = useState('')
  const [isSubmitting, setIsSubmitting] = useState(false)
  const [currentMatch, setCurrentMatch] = useState<MatchState | null>(null)
  const [record, setRecord] = useState<ProfileRecord | null>(null)
  const [actionError, setActionError] = useState('')
  const [busy, setBusy] = useState(false)

  // On page load, ask the server whether the session cookie is still valid.
  useEffect(() => {
    let cancelled = false
    getCurrentUser()
      .then((current) => {
        if (cancelled) return
        setUser(current)
        if (!current && askedToSignIn) setIsSignInOpen(true)
      })
      .catch(() => {
        if (!cancelled) setUser(null)
      })
    return () => {
      cancelled = true
    }
  }, [askedToSignIn])

  useEffect(() => {
    if (!user) {
      setCurrentMatch(null)
      setRecord(null)
      return
    }
    let cancelled = false
    getCurrentMatch()
      .then((match) => {
        if (!cancelled) setCurrentMatch(match)
      })
      .catch(() => {})
    getProfile(user.username)
      .then((profile) => {
        if (!cancelled) setRecord(profile.record)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [user])

  function openSignIn() {
    setAuthError('')
    setIsSignInOpen(true)
  }

  function closeSignIn() {
    setIsSignInOpen(false)
    setAuthError('')
  }

  // Runs a sign-in or sign-up action, then loads the user from the new session.
  async function runAuth(action: () => Promise<void>) {
    if (isSubmitting) return
    setIsSubmitting(true)
    setAuthError('')
    try {
      await action()
      const current = await getCurrentUser()
      if (!current) {
        setAuthError('Signed in, but no session was saved. Check that the server is running.')
        return
      }
      setUser(current)
      setPassword('')
      setIsSignInOpen(false)
    } catch (error) {
      setAuthError(describeAuthError(error))
    } finally {
      setIsSubmitting(false)
    }
  }

  function handleSignIn(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    void runAuth(() => login(username, password))
  }

  // Register does not log in, so sign up is register followed by login.
  function handleSignUp() {
    void runAuth(async () => {
      await register(username, password)
      await login(username, password)
    })
  }

  async function handleLogout() {
    try {
      await logout()
    } catch (error) {
      console.error('[Beat4Beat] Logout failed', error)
    }
    setUser(null)
  }

  // Every play option needs a session, so signed-out players get the sign-in dialog first.
  async function play(action: () => Promise<string>) {
    if (!user) {
      openSignIn()
      return
    }
    if (busy) return
    setBusy(true)
    setActionError('')
    try {
      navigate(await action())
    } catch (error) {
      setActionError(errorMessage(error))
      getCurrentMatch()
        .then(setCurrentMatch)
        .catch(() => {})
    } finally {
      setBusy(false)
    }
  }

  function handleSolo() {
    void play(async () => `/solo/${(await startGame()).id}`)
  }

  function handleCreateMatch() {
    void play(async () => `/match/${(await createMatch()).id}`)
  }

  function handleJoin(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const code = lobbyCode.trim()
    if (user && code.length === 0) {
      setActionError('Type the 6-character code your friend sent you.')
      return
    }
    void play(async () => `/match/${(await joinMatch(code)).id}`)
  }

  return (
    <div className="home-page">
      <header className="home-header">
        <a className="brand" href="/" aria-label="Beat4Beat home">
          <span>Beat4Beat</span>
        </a>
        <nav className="header-actions" aria-label="Main navigation">
          <Link className="header-link" to="/search">
            Catalog
          </Link>
          {user && (
            <Link className="header-link" to={`/profile/${encodeURIComponent(user.username)}`}>
              Profile
            </Link>
          )}
          {user?.role === 'moderator' && (
            <Link className="header-link" to="/moderation">
              Moderator
            </Link>
          )}
          {user ? (
            <>
              <span className="signed-in-name">{user.displayName ?? user.username}</span>
              <button className="sign-in-button" type="button" onClick={() => void handleLogout()}>
                Log out
              </button>
            </>
          ) : (
            <button className="sign-in-button" type="button" onClick={openSignIn}>
              Sign in
            </button>
          )}
        </nav>
      </header>

      <main className="home-main">
        <section className="home-hero" aria-labelledby="home-title">
          <p className="season-label"><span /> Season 1: The Play Button</p>
          <h1 id="home-title">Connect the Tracks,<br />Rule the Playlist.</h1>
          <p className="hero-description">
            Link songs through the artists, producers, writers and albums they share. Every credit
            only works three times, and a turn that runs out costs a life.
          </p>
          <div className="hero-rule" aria-hidden="true">
            <span />
            <span />
            <span />
          </div>
        </section>

        {currentMatch && (
          <section className="resume-banner" aria-live="polite">
            <span>
              {currentMatch.status === 'waiting'
                ? `Your match is waiting for an opponent (code ${currentMatch.inviteCode ?? ''}).`
                : 'You have a match in progress.'}
            </span>
            <Link className="resume-link" to={`/match/${currentMatch.id}`}>
              Resume <span aria-hidden="true">→</span>
            </Link>
          </section>
        )}

        {actionError && (
          <p className="home-error" role="alert">
            {actionError}
          </p>
        )}

        <section className="lobby-options" aria-label="Choose how to play">
          <button className="mode-card create-card" type="button" disabled={busy} onClick={handleCreateMatch}>
            <span className="card-icon create-icon" aria-hidden="true">＋</span>
            <span className="mode-title">CREATE MATCH</span>
            <span className="mode-subtitle">Get a code and play<br />a friend head to head.</span>
            <span className="card-action">SET UP A GAME <span aria-hidden="true">↗</span></span>
          </button>

          <button className="mode-card quick-card" type="button" disabled={busy} onClick={handleSolo}>
            <span className="play-icon" aria-hidden="true"><span /></span>
            <span className="mode-title">SOLO RUN</span>
            <span className="mode-subtitle">HOW LONG CAN YOUR CHAIN GET?</span>
            <span className="card-action">START PLAYING <span aria-hidden="true">↗</span></span>
          </button>

          <form className="mode-card join-card" onSubmit={handleJoin}>
            <span className="card-icon join-icon" aria-hidden="true">↗</span>
            <span className="mode-title">JOIN MATCH</span>
            <label className="visually-hidden" htmlFor="lobby-code">Invite code</label>
            <input
              id="lobby-code"
              className="lobby-code-input"
              type="text"
              placeholder="Enter Code..."
              autoComplete="off"
              maxLength={12}
              value={lobbyCode}
              onChange={(event) => setLobbyCode(event.target.value)}
            />
            <button className="join-submit" type="submit" disabled={busy}>
              JOIN <span aria-hidden="true">→</span>
            </button>
          </form>
        </section>

        {user && record ? (
          <section className="live-stats" aria-label="Your record">
            <div className="stat-item">
              <span className="stat-value">{record.bestSoloChain}</span>
              <span className="stat-label">BEST SOLO CHAIN</span>
            </div>
            <div className="stat-item">
              <span className="stat-value">{record.matchesWon}</span>
              <span className="stat-label">MATCHES WON</span>
            </div>
            <div className="stat-item">
              <span className="stat-value">{record.matchesLost}</span>
              <span className="stat-label">MATCHES LOST</span>
            </div>
            <div className="stat-item">
              <Link className="stat-value stat-link" to={`/profile/${encodeURIComponent(user.username)}`}>
                →
              </Link>
              <span className="stat-label">FULL HISTORY</span>
            </div>
          </section>
        ) : (
          <section className="live-stats" aria-label="How to play">
            <div className="stat-item">
              <span className="stat-value">1</span>
              <span className="stat-label">START FROM A SONG</span>
            </div>
            <div className="stat-item">
              <span className="stat-value">2</span>
              <span className="stat-label">NAME A SONG THAT SHARES A CREDIT</span>
            </div>
            <div className="stat-item">
              <span className="stat-value">3×</span>
              <span className="stat-label">EACH CREDIT LINKS THREE TIMES</span>
            </div>
            <div className="stat-item">
              <span className="stat-value">3 ♥</span>
              <span className="stat-label">LIVES IN A MATCH</span>
            </div>
          </section>
        )}
      </main>

      {isSignInOpen && (
        <div
          className="modal-backdrop"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget) closeSignIn()
          }}
        >
          <section
            className="sign-in-modal"
            role="dialog"
            aria-modal="true"
            aria-labelledby="sign-in-title"
          >
            <button
              className="modal-close"
              type="button"
              aria-label="Close sign in dialog"
              onClick={closeSignIn}
            >
              ×
            </button>
            <p className="modal-kicker">WELCOME BACK</p>
            <h2 id="sign-in-title">Get in the game.</h2>
            <form className="auth-form" onSubmit={handleSignIn}>
              <label htmlFor="username">Username</label>
              <input
                id="username"
                name="username"
                type="text"
                autoComplete="username"
                value={username}
                onChange={(event) => setUsername(event.target.value)}
              />
              <label htmlFor="password">Password</label>
              <input
                id="password"
                name="password"
                type="password"
                autoComplete="current-password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
              />
              {authError && (
                <p className="auth-error" role="alert">
                  {authError}
                </p>
              )}
              <div className="auth-actions">
                <button type="submit" disabled={isSubmitting}>
                  SIGN IN
                </button>
                <button
                  className="signup-action"
                  type="button"
                  disabled={isSubmitting}
                  onClick={handleSignUp}
                >
                  SIGN UP
                </button>
              </div>
            </form>
            <button className="modal-cancel" type="button" onClick={closeSignIn}>
              Cancel
            </button>
          </section>
        </div>
      )}
    </div>
  )
}

export default Home
