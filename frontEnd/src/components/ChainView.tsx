import { useState, type FormEvent } from 'react'
import type { ChainLink } from '../api/generated/ChainLink'
import type { CreditUse } from '../api/generated/CreditUse'
import type { RecordingSummary } from '../api/generated/RecordingSummary'
import type { ReportStatus } from '../api/generated/ReportStatus'
import { createReport } from '../api/reports'
import { errorMessage, MAX_USES } from '../lib/messages'
import { CoverArt } from './SongSearch'

export function SongRow({ song, label }: { song: RecordingSummary; label: string }) {
  return (
    <div className="song-row">
      <CoverArt releaseId={song.releaseId} title={song.title} className="song-row-cover" />
      <div className="song-row-text">
        <span className="song-row-label">{label}</span>
        <span className="song-row-title">{song.title}</span>
        <span className="song-row-meta">
          {song.artistName}
          {song.year ? ` · ${song.year}` : ''}
        </span>
      </div>
    </div>
  )
}

type ChainViewProps = {
  opening: RecordingSummary
  links: ChainLink[]
  reports?: Record<string, ReportStatus>
  onReported?: (creditId: string, status: ReportStatus) => void
}

// Newest link first, so the song to link from is always at the top.
export function ChainView({ opening, links, reports, onReported }: ChainViewProps) {
  const newestFirst = [...links].sort((a, b) => b.position - a.position)
  return (
    <ol className="chain" aria-label="Song chain, newest first">
      {newestFirst.map((link) => (
        <li className="chain-item" key={link.position}>
          <SongRow song={link.recording} label={`Link ${link.position}`} />
          <div className="chain-credit">
            <span>
              linked by <strong>{link.credit.name}</strong>
              <span className="chain-role">{link.credit.role}</span>
            </span>
            <span className="chain-uses">
              use {link.usesAfter} of {MAX_USES}
            </span>
          </div>
          {onReported && (
            <ReportControl
              link={link}
              status={reports?.[link.credit.creditId]}
              onReported={onReported}
            />
          )}
        </li>
      ))}
      <li className="chain-item chain-item--opening">
        <SongRow song={opening} label="Opening song" />
      </li>
    </ol>
  )
}

function ReportControl({
  link,
  status,
  onReported,
}: {
  link: ChainLink
  status: ReportStatus | undefined
  onReported: (creditId: string, status: ReportStatus) => void
}) {
  const [isOpen, setIsOpen] = useState(false)
  const [explanation, setExplanation] = useState('')
  const [sending, setSending] = useState(false)
  const [error, setError] = useState('')
  // Reports only carry the credit, so the song goes in front of the note for the moderator.
  const context = `“${link.credit.name}” on “${link.recording.title}”: `
  const room = Math.max(50, 500 - context.length)

  if (status) {
    return (
      <p className={`report-status report-status--${status}`}>
        Reported · <strong>{status === 'open' ? 'Waiting for review' : 'Reviewed'}</strong>
      </p>
    )
  }

  if (!isOpen) {
    return (
      <button className="link-button" type="button" onClick={() => setIsOpen(true)}>
        Report this credit
      </button>
    )
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (sending) return
    if (!explanation.trim()) {
      setError('Say what looks wrong about this credit.')
      return
    }
    setSending(true)
    setError('')
    try {
      const report = await createReport({
        creditId: link.credit.creditId,
        // the server counts characters, so cut by code point
        explanation: Array.from(`${context}${explanation.trim()}`).slice(0, 500).join(''),
      })
      onReported(link.credit.creditId, report.status)
    } catch (caught) {
      setError(errorMessage(caught))
    } finally {
      setSending(false)
    }
  }

  return (
    <form className="report-form" onSubmit={(event) => void handleSubmit(event)}>
      <label htmlFor={`report-${link.position}`}>
        What's wrong with “{link.credit.name}” on “{link.recording.title}”?
      </label>
      <textarea
        id={`report-${link.position}`}
        rows={2}
        maxLength={room}
        value={explanation}
        onChange={(event) => setExplanation(event.target.value)}
        autoFocus
      />
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}
      <div className="report-actions">
        <button className="button button--small" type="submit" disabled={sending}>
          {sending ? 'Sending…' : 'Send report'}
        </button>
        <button className="button button--ghost button--small" type="button" onClick={() => setIsOpen(false)}>
          Cancel
        </button>
      </div>
    </form>
  )
}

export function CreditUsesPanel({ uses }: { uses: CreditUse[] }) {
  if (uses.length === 0) {
    return <p className="muted">No credits used yet. Each credit can make {MAX_USES} links.</p>
  }
  const sorted = [...uses].sort(
    (a, b) => b.used - a.used || a.credit.name.localeCompare(b.credit.name),
  )
  return (
    <ul className="uses-list" aria-label="Credit uses">
      {sorted.map((use) => (
        <li
          key={use.credit.creditId}
          className={`uses-item${use.remaining === 0 ? ' uses-item--done' : ''}`}
        >
          <span className="uses-name">{use.credit.name}</span>
          <span className="uses-pips" aria-hidden="true">
            {Array.from({ length: MAX_USES }, (_, index) => (
              <span key={index} className={index < use.used ? 'pip pip--on' : 'pip'} />
            ))}
          </span>
          <span className="uses-count">
            {use.remaining === 0 ? 'USED UP' : `${use.remaining} left`}
          </span>
        </li>
      ))}
    </ul>
  )
}
