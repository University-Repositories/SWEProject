import { useCallback, useEffect, useState } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { ApiRequestError, getCurrentUser } from './api/auth'
import { getRecording } from './api/catalog'
import type { RecordingDetail } from './api/generated/RecordingDetail'
import type { RecordingSummary } from './api/generated/RecordingSummary'
import { CreditList } from './components/CreditList'
import { CoverArt, SongSearch } from './components/SongSearch'
import './SearchPage.css'

function SearchPage() {
  const navigate = useNavigate()
  const [selectedSong, setSelectedSong] = useState<RecordingDetail | null>(null)
  const [isLoadingDetail, setIsLoadingDetail] = useState(false)
  const [detailError, setDetailError] = useState('')

  const redirectToLogin = useCallback(() => {
    navigate('/')
  }, [navigate])

  useEffect(() => {
    let cancelled = false
    getCurrentUser()
      .then((user) => {
        if (!cancelled && !user) redirectToLogin()
      })
      .catch(() => {
        if (!cancelled) redirectToLogin()
      })
    return () => {
      cancelled = true
    }
  }, [redirectToLogin])

  async function handleSelectSong(summary: RecordingSummary) {
    setIsLoadingDetail(true)
    setDetailError('')
    try {
      const detail = await getRecording(summary.id)
      setSelectedSong(detail)
    } catch (error) {
      if (error instanceof ApiRequestError && error.status === 401) {
        redirectToLogin()
        return
      }
      setDetailError('Could not load recording details. Try selecting the song again.')
    } finally {
      setIsLoadingDetail(false)
    }
  }

  return (
    <main className="search-page">
      <header className="search-page-header">
        <Link className="search-back-link" to="/">
          ← Back to Home
        </Link>
        <h1>Catalog Search &amp; Song Detail</h1>
      </header>

      <div className="search-page-grid">
        <section className="search-panel" aria-label="Catalog search">
          <h2>Find a Recording</h2>
          <SongSearch
            onSelect={(song) => void handleSelectSong(song)}
            onUnauthorized={redirectToLogin}
            autoFocus
          />
        </section>

        <section className="search-panel" aria-label="Recording detail">
          <h2>Song Detail</h2>
          {isLoadingDetail && (
            <p className="song-search-state" role="status">
              Loading recording credits…
            </p>
          )}
          {!isLoadingDetail && detailError && (
            <p className="song-search-state song-search-state--error" role="alert">
              {detailError}
            </p>
          )}
          {!isLoadingDetail && !detailError && !selectedSong && (
            <p className="song-search-state">
              Select a recording from the search results to view its cover art, metadata, and credits grouped by role.
            </p>
          )}
          {!isLoadingDetail && selectedSong && (
            <article className="recording-detail-card">
              <div className="recording-detail-top">
                <CoverArt
                  releaseId={selectedSong.releaseId}
                  title={selectedSong.title}
                  className="recording-detail-cover"
                />
                <div className="recording-detail-meta">
                  <p className="recording-id-badge">ID: {selectedSong.id}</p>
                  <h3>{selectedSong.title}</h3>
                  <p className="recording-artist">{selectedSong.artistName}</p>
                  <p className="recording-year">
                    Year: {selectedSong.year ?? 'Unknown'}
                  </p>
                </div>
              </div>
              <CreditList credits={selectedSong.credits} />
            </article>
          )}
        </section>
      </div>
    </main>
  )
}

export default SearchPage
