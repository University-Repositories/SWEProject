import { request } from './auth'
import type { GameSummary } from './generated/GameSummary'
import type { Profile } from './generated/Profile'

export const HISTORY_PAGE = 20

export async function getProfile(username: string): Promise<Profile> {
  const response = await request(`/api/users/${encodeURIComponent(username)}`)
  return (await response.json()) as Profile
}

export async function updateProfile(displayName: string, bio: string): Promise<Profile> {
  const response = await request('/api/users/me', {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ displayName, bio }),
  })
  return (await response.json()) as Profile
}

// Ended games, newest first. Pass the last endedAt to get the next page.
export async function getHistory(username: string, before?: string): Promise<GameSummary[]> {
  const params = new URLSearchParams({ limit: String(HISTORY_PAGE) })
  if (before) params.set('before', before)
  const response = await request(`/api/users/${encodeURIComponent(username)}/games?${params}`)
  return (await response.json()) as GameSummary[]
}
