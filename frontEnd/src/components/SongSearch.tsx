import { useEffect, useRef, useState, type KeyboardEvent } from 'react'
import { searchSongs } from '../api/catalog'
import type { RecordingSummary } from '../api/generated/RecordingSummary'
import './SongSearch.css'

export type SongSearchProps = {
  onSelect: (song: RecordingSummary) => void
  onUnauthorized?: () => void
  placeholder?: string
  disabled?: boolean
  autoFocus?: boolean
}

const FALLBACK_COVER = `data:image/svg+xml,${encodeURIComponent(
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120"><rect width="120" height="120" fill="#15151f"/><circle cx="60" cy="60" r="44" fill="#2a2438"/><circle cx="60" cy="60" r="15" fill="#111219"/><circle cx="60" cy="60" r="4" fill="#c5fa57"/></svg>`
)}`

export function CoverArt({
  releaseId,
  title,
  className = 'cover-thumb',
}: {
  releaseId: string | null
  title: string
  className?: string
}) {
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    setFailed(false)
  }, [releaseId])

  const src =
    releaseId && !failed
      ? `https://coverartarchive.org/release/${encodeURIComponent(releaseId)}/front-250`
      : FALLBACK_COVER

  return (
    <img
      className={className}
      src={src}
      alt={`${title} cover art`}
      loading="lazy"
      onError={() => setFailed(true)}
    />
  )
}

export function SongSearch({
  onSelect,
  onUnauthorized,
  placeholder = 'Search by song title or artist...',
  disabled = false,
  autoFocus = false,
}: SongSearchProps) {
  const [query, setQuery] = useState('')
  const [results, setResults] = useState<RecordingSummary[]>([])
  const [activeIndex, setActiveIndex] = useState(-1)
  const [isLoading, setIsLoading] = useState(false)
  const [errorMessage, setErrorMessage] = useState('')
  const [hasSearched, setHasSearched] = useState(false)
  const inputRef = useRef<HTMLInputElement>(null)

  const trimmed = query.trim()

  useEffect(() => {
    if (trimmed.length < 2) {
      setResults([])
      setActiveIndex(-1)
      setIsLoading(false)
      setErrorMessage('')
      setHasSearched(false)
      return
    }

    let cancelled = false
    setIsLoading(true)
    setErrorMessage('')

    const timer = setTimeout(() => {
      searchSongs(trimmed, 10)
        .then((items) => {
          if (cancelled) return
          setResults(items)
          setActiveIndex(items.length > 0 ? 0 : -1)
          setHasSearched(true)
        })
        .catch((error: unknown) => {
          if (cancelled) return
          if (
            typeof error === 'object' &&
            error !== null &&
            'status' in error &&
            (error as { status: number }).status === 401
          ) {
            onUnauthorized?.()
            return
          }
          setResults([])
          setActiveIndex(-1)
          setErrorMessage('Could not search songs right now. Try again.')
          setHasSearched(true)
        })
        .finally(() => {
          if (!cancelled) setIsLoading(false)
        })
    }, 250)

    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [trimmed, onUnauthorized])

  function pickResult(song: RecordingSummary) {
    setQuery('')
    setResults([])
    setActiveIndex(-1)
    setHasSearched(false)
    onSelect(song)
  }

  function handleKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === 'Escape') {
      if (query.length > 0 || results.length > 0) {
        event.preventDefault()
        setQuery('')
        setResults([])
        setActiveIndex(-1)
        setHasSearched(false)
      }
      return
    }

    if (results.length === 0) return

    if (event.key === 'ArrowDown') {
      event.preventDefault()
      setActiveIndex((index) => (index + 1) % results.length)
    } else if (event.key === 'ArrowUp') {
      event.preventDefault()
      setActiveIndex((index) => (index <= 0 ? results.length - 1 : index - 1))
    } else if (event.key === 'Enter' && activeIndex >= 0 && activeIndex < results.length) {
      event.preventDefault()
      pickResult(results[activeIndex])
    }
  }

  const titleCounts = new Map<string, number>()
  for (const item of results) {
    const key = item.title.toLowerCase()
    titleCounts.set(key, (titleCounts.get(key) ?? 0) + 1)
  }

  return (
    <div className="song-search">
      <label className="visually-hidden" htmlFor="song-search-input">
        Search songs
      </label>
      <input
        ref={inputRef}
        id="song-search-input"
        className="song-search-input"
        type="text"
        role="combobox"
        aria-expanded={results.length > 0}
        aria-controls="song-search-listbox"
        aria-activedescendant={
          activeIndex >= 0 && results[activeIndex]
            ? `song-option-${results[activeIndex].id}`
            : undefined
        }
        placeholder={placeholder}
        autoComplete="off"
        autoFocus={autoFocus}
        disabled={disabled}
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        onKeyDown={handleKeyDown}
      />

      {trimmed.length === 0 && (
        <p className="song-search-hint">Type at least 2 characters to search the catalog.</p>
      )}

      {trimmed.length === 1 && (
        <p className="song-search-hint">Keep typing — enter at least 2 characters to search.</p>
      )}

      {isLoading && (
        <p className="song-search-state" role="status">
          Searching catalog…
        </p>
      )}

      {!isLoading && errorMessage && (
        <p className="song-search-state song-search-state--error" role="alert">
          {errorMessage}
        </p>
      )}

      {!isLoading && !errorMessage && trimmed.length >= 2 && hasSearched && results.length === 0 && (
        <p className="song-search-state" role="status">
          No recordings found for “{trimmed}”.
        </p>
      )}

      {!isLoading && results.length > 0 && (
        <ul
          id="song-search-listbox"
          className="song-search-results"
          role="listbox"
          aria-label="Matching songs"
        >
          {results.map((song, index) => {
            const isActive = index === activeIndex
            const isDuplicateTitle = (titleCounts.get(song.title.toLowerCase()) ?? 0) > 1
            return (
              <li
                key={song.id}
                id={`song-option-${song.id}`}
                role="option"
                aria-selected={isActive}
                className={`song-search-item${isActive ? ' song-search-item--active' : ''}`}
                onMouseEnter={() => setActiveIndex(index)}
                onMouseDown={(event) => {
                  event.preventDefault()
                  pickResult(song)
                }}
              >
                <CoverArt releaseId={song.releaseId} title={song.title} />
                <div className="song-search-info">
                  <span className="song-search-title">
                    {song.title}
                    {isDuplicateTitle && (
                      <span className="song-search-id-tag">#{song.id.slice(0, 8)}</span>
                    )}
                  </span>
                  <span className="song-search-meta">
                    {song.artistName} · {song.year ?? 'Year unknown'}
                    {song.releaseId ? '' : ' · Single / No release art'}
                  </span>
                </div>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
