import { useEffect, useRef, useState } from 'react'
import { getRecording } from '../api/catalog'
import type { RecordingDetail } from '../api/generated/RecordingDetail'
import type { RecordingSummary } from '../api/generated/RecordingSummary'
import { MAX_USES, errorMessage, isUnauthenticated } from '../lib/messages'
import { SongRow } from './ChainView'
import { CreditList, groupCreditsByPerson, type CreditGroup } from './CreditList'
import { SongSearch } from './SongSearch'

type MovePickerProps = {
  previous: RecordingSummary
  playedIds: Set<string>
  creditUses: Record<string, number>
  // Returns a message to show when the move was not accepted.
  onSubmit: (recordingId: string, creditId: string) => Promise<string | null>
  onUnauthorized: () => void
}

export function MovePicker({
  previous,
  playedIds,
  creditUses,
  onSubmit,
  onUnauthorized,
}: MovePickerProps) {
  const [picked, setPicked] = useState<RecordingDetail | null>(null)
  const [previousCredits, setPreviousCredits] = useState<Set<string>>(() => new Set())
  const [credit, setCredit] = useState<CreditGroup | null>(null)
  const [loading, setLoading] = useState(false)
  const [submitting, setSubmitting] = useState(false)
  const [message, setMessage] = useState('')
  const creditsRef = useRef<HTMLDivElement>(null)
  const changeRef = useRef<HTMLButtonElement>(null)
  const submitRef = useRef<HTMLButtonElement>(null)
  const sending = useRef(false)

  useEffect(() => {
    let cancelled = false
    getRecording(previous.id)
      .then((detail) => {
        if (!cancelled) setPreviousCredits(new Set(detail.credits.map((c) => c.creditId)))
      })
      .catch(() => {
        if (!cancelled) setPreviousCredits(new Set())
      })
    return () => {
      cancelled = true
    }
  }, [previous.id])

  // Focus the first credit that can link, or Change song when none can.
  useEffect(() => {
    if (!picked) return
    const first = creditsRef.current?.querySelector<HTMLButtonElement>('button:not(:disabled)')
    ;(first ?? changeRef.current)?.focus()
  }, [picked])

  useEffect(() => {
    if (credit) submitRef.current?.focus()
  }, [credit])

  async function pick(song: RecordingSummary) {
    setMessage('')
    setCredit(null)
    setLoading(true)
    try {
      setPicked(await getRecording(song.id))
    } catch (error) {
      if (isUnauthenticated(error)) onUnauthorized()
      setMessage(errorMessage(error))
    } finally {
      setLoading(false)
    }
  }

  function reset() {
    setPicked(null)
    setCredit(null)
    setMessage('')
  }

  async function submit() {
    if (!picked || !credit || sending.current) return
    sending.current = true
    setSubmitting(true)
    setMessage('')
    try {
      const problem = await onSubmit(picked.id, credit.creditId)
      if (problem) {
        setMessage(problem)
      } else {
        reset()
      }
    } finally {
      sending.current = false
      setSubmitting(false)
    }
  }

  if (!picked) {
    return (
      <div className="picker">
        <p className="picker-step">
          <span className="step-number">1</span>
          Find a song that shares a credit with <strong>“{previous.title}”</strong>
        </p>
        <SongSearch
          onSelect={(song) => void pick(song)}
          onUnauthorized={onUnauthorized}
          placeholder="Search by song title…"
          autoFocus
        />
        {loading && (
          <p className="muted" role="status">
            Loading credits…
          </p>
        )}
        {message && (
          <p className="form-error" role="alert">
            {message}
          </p>
        )}
      </div>
    )
  }

  const shared = new Set(
    picked.credits.filter((c) => previousCredits.has(c.creditId)).map((c) => c.creditId),
  )
  const alreadyPlayed = playedIds.has(picked.id)
  // Only credits that are also on the previous song can be picked, and a song already in the chain can't be.
  const linkable = alreadyPlayed ? [] : picked.credits.filter((c) => shared.has(c.creditId))
  const blocked = groupCreditsByPerson(picked.credits.filter((c) => !linkable.includes(c)))
  // A shared credit with no uses left can't link either.
  const usable = linkable.filter((c) => (creditUses[c.creditId] ?? 0) < MAX_USES)

  return (
    <div className="picker">
      <div className="picker-selected">
        <SongRow song={picked} label="Your pick" />
        <button ref={changeRef} className="link-button" type="button" onClick={reset}>
          Change song
        </button>
      </div>
      <p className="picker-step">
        <span className="step-number">2</span>
        Pick the credit that links it to <strong>“{previous.title}”</strong>
      </p>
      {alreadyPlayed ? (
        <p className="picker-warning">This song is already in the chain. Try another song.</p>
      ) : (
        usable.length === 0 && (
          <p className="picker-warning">
            {shared.size === 0
              ? `None of these credits are on “${previous.title}”.`
              : `The credits this song shares with “${previous.title}” are used up.`}{' '}
            Try another song.
          </p>
        )
      )}
      <div ref={creditsRef} className="picker-credits">
        {linkable.length > 0 && (
          <CreditList
            credits={linkable}
            creditUses={creditUses}
            onSelectCredit={setCredit}
            disabled={submitting}
            onEscape={reset}
          />
        )}
        {blocked.length > 0 && (
          <div className="credit-select-list" aria-label="Credits that don't link">
            {blocked.map((group) => (
              <button key={group.creditId} type="button" className="credit-option" disabled>
                <span className="credit-option-header">
                  <span className="credit-option-name">{group.name}</span>
                </span>
                <span className="credit-option-meta">{group.roles.join(', ')}</span>
              </button>
            ))}
          </div>
        )}
      </div>
      <div className="picker-submit">
        <button
          ref={submitRef}
          className="button"
          type="button"
          disabled={!credit || submitting}
          onClick={() => void submit()}
        >
          {submitting ? 'Linking…' : credit ? `Link with ${credit.name}` : 'Choose a credit'}
        </button>
      </div>
      {message && (
        <p className="form-error" role="alert">
          {message}
        </p>
      )}
    </div>
  )
}
