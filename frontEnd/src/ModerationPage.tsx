import { useCallback, useEffect, useState, type FormEvent } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { ApiRequestError, getCurrentUser } from './api/auth'
import type { User } from './api/generated/User'
import {
  listOpenReports,
  resolveReport,
  type ModerationReport,
  type ReportDecision,
} from './api/moderation'
import './ModerationPage.css'

type PageStatus = 'loading' | 'forbidden' | 'ready' | 'error'

function ModerationPage() {
  const navigate = useNavigate()
  const [user, setUser] = useState<User | null>(null)
  const [pageStatus, setPageStatus] = useState<PageStatus>('loading')
  const [reports, setReports] = useState<ModerationReport[]>([])
  const [errorMessage, setErrorMessage] = useState('')
  const [decisions, setDecisions] = useState<Record<string, ReportDecision>>({})
  const [reasons, setReasons] = useState<Record<string, string>>({})
  const [formErrors, setFormErrors] = useState<Record<string, string>>({})
  const [submittingId, setSubmittingId] = useState<string | null>(null)

  const loadReports = useCallback(async () => {
    setPageStatus('loading')
    setErrorMessage('')
    try {
      const openReports = await listOpenReports()
      setReports(openReports)
      setPageStatus('ready')
    } catch (error) {
      if (error instanceof ApiRequestError) {
        if (error.status === 401) {
          navigate('/')
          return
        }
        if (error.status === 403) {
          setPageStatus('forbidden')
          return
        }
      }
      setErrorMessage('Could not load open reports. Check that the server is running.')
      setPageStatus('error')
    }
  }, [navigate])

  useEffect(() => {
    let cancelled = false
    getCurrentUser()
      .then((current) => {
        if (cancelled) return
        if (!current) {
          navigate('/')
          return
        }
        setUser(current)
        if (current.role !== 'moderator') {
          setPageStatus('forbidden')
          return
        }
        void loadReports()
      })
      .catch(() => {
        if (!cancelled) navigate('/')
      })
    return () => {
      cancelled = true
    }
  }, [navigate, loadReports])

  async function handleResolve(event: FormEvent<HTMLFormElement>, reportId: string) {
    event.preventDefault()
    if (submittingId) return

    const decision = decisions[reportId] ?? 'upheld'
    const reason = (reasons[reportId] ?? '').trim()
    if (!reason) {
      setFormErrors((current) => ({
        ...current,
        [reportId]: 'Enter a short reason before resolving this report.',
      }))
      return
    }

    setSubmittingId(reportId)
    setFormErrors((current) => ({ ...current, [reportId]: '' }))
    try {
      await resolveReport(reportId, { decision, reason })
      setReports((current) => current.filter((item) => item.id !== reportId))
    } catch (error) {
      if (error instanceof ApiRequestError) {
        if (error.status === 401) {
          navigate('/')
          return
        }
        if (error.status === 403) {
          setPageStatus('forbidden')
          return
        }
      }
      setFormErrors((current) => ({
        ...current,
        [reportId]: 'Could not resolve this report. Try again.',
      }))
    } finally {
      setSubmittingId(null)
    }
  }

  return (
    <main className="mod-page">
      <header className="mod-header">
        <Link className="mod-back-link" to="/">
          ← Back to Home
        </Link>
        <h1>Moderation Queue</h1>
        {user && <span className="mod-user-pill">{user.username} · {user.role.toUpperCase()}</span>}
      </header>

      {pageStatus === 'loading' && (
        <section className="mod-panel">
          <p className="mod-state" role="status">Loading open reports…</p>
        </section>
      )}

      {pageStatus === 'forbidden' && (
        <section className="mod-panel" role="alert">
          <h2>Access Restricted</h2>
          <p className="mod-state">This page is for moderators.</p>
          <Link className="mod-primary-link" to="/">
            Return to Home
          </Link>
        </section>
      )}

      {pageStatus === 'error' && (
        <section className="mod-panel" role="alert">
          <p className="mod-state mod-state--error">{errorMessage}</p>
          <button className="mod-action-button" type="button" onClick={() => void loadReports()}>
            Retry
          </button>
        </section>
      )}

      {pageStatus === 'ready' && (
        <section className="mod-panel" aria-label="Open link reports">
          <div className="mod-panel-top">
            <h2>Open Reports ({reports.length})</h2>
            <button className="mod-refresh-button" type="button" onClick={() => void loadReports()}>
              Refresh
            </button>
          </div>

          {reports.length === 0 ? (
            <p className="mod-state" role="status">
              No open reports in the queue.
            </p>
          ) : (
            <div className="mod-report-list">
              {reports.map((report) => {
                const selectedDecision = decisions[report.id] ?? 'upheld'
                const reasonValue = reasons[report.id] ?? ''
                const formError = formErrors[report.id] ?? ''
                const isBusy = submittingId === report.id

                return (
                  <article className="mod-report-card" key={report.id}>
                    <div className="mod-report-meta">
                      <span className="mod-status-badge">{report.status.toUpperCase()}</span>
                      <span>
                        Reporter: <strong>{report.reporterUsername ?? 'Player'}</strong>
                      </span>
                      <span>{new Date(report.createdAt).toLocaleString()}</span>
                    </div>

                    <div className="mod-report-subject">
                      <p>
                        <span>SONG</span>
                        {report.songTitle
                          ? `${report.songTitle}${report.artistName ? ` — ${report.artistName}` : ''}`
                          : report.moveId
                            ? `Move ${report.moveId}`
                            : 'Reported link'}
                      </p>
                      <p>
                        <span>CREDIT</span>
                        {report.creditName
                          ? `${report.creditName}${report.creditRole ? ` (${report.creditRole})` : ''}`
                          : report.creditId ?? 'Not specified'}
                      </p>
                      <p>
                        <span>EXPLANATION</span>
                        {report.explanation}
                      </p>
                    </div>

                    <form
                      className="mod-resolve-form"
                      onSubmit={(event) => void handleResolve(event, report.id)}
                    >
                      <div className="mod-decision-row">
                        <label htmlFor={`decision-${report.id}`}>Decision</label>
                        <select
                          id={`decision-${report.id}`}
                          value={selectedDecision}
                          disabled={isBusy}
                          onChange={(event) =>
                            setDecisions((current) => ({
                              ...current,
                              [report.id]: event.target.value as ReportDecision,
                            }))
                          }
                        >
                          <option value="upheld">Uphold report</option>
                          <option value="dismissed">Dismiss report</option>
                        </select>
                      </div>

                      <div className="mod-reason-row">
                        <label htmlFor={`reason-${report.id}`}>Moderator reason</label>
                        <input
                          id={`reason-${report.id}`}
                          type="text"
                          placeholder="Explain why this report is upheld or dismissed..."
                          value={reasonValue}
                          disabled={isBusy}
                          onChange={(event) =>
                            setReasons((current) => ({
                              ...current,
                              [report.id]: event.target.value,
                            }))
                          }
                        />
                        <button className="mod-action-button" type="submit" disabled={isBusy}>
                          {isBusy ? 'Saving…' : 'Resolve Report'}
                        </button>
                      </div>

                      {formError && (
                        <p className="mod-form-error" role="alert">
                          {formError}
                        </p>
                      )}
                    </form>
                  </article>
                )
              })}
            </div>
          )}
        </section>
      )}
    </main>
  )
}

export default ModerationPage
