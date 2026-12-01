import { ApiRequestError, postJson, request } from './auth'
import type { MatchMoveResult } from './generated/MatchMoveResult'
import type { MatchState } from './generated/MatchState'

// Creates a waiting match with an invite code for the other player.
export async function createMatch(): Promise<MatchState> {
  const response = await request('/api/matches', { method: 'POST' })
  return (await response.json()) as MatchState
}

export async function joinMatch(inviteCode: string): Promise<MatchState> {
  const response = await request('/api/matches/join', postJson({ inviteCode }))
  return (await response.json()) as MatchState
}

// The waiting or active match the player is in, or null when there is none.
export async function getCurrentMatch(): Promise<MatchState | null> {
  try {
    const response = await request('/api/matches/current')
    return (await response.json()) as MatchState
  } catch (error) {
    if (error instanceof ApiRequestError && error.status === 404) return null
    throw error
  }
}

// Reading a match also applies any turn that ran out, so polling keeps both screens in step.
export async function getMatch(id: string): Promise<MatchState> {
  const response = await request(`/api/matches/${encodeURIComponent(id)}`)
  return (await response.json()) as MatchState
}

export async function submitMatchMove(
  id: string,
  turnNumber: number,
  recordingId: string,
  creditId: string,
): Promise<MatchMoveResult> {
  const response = await request(
    `/api/matches/${encodeURIComponent(id)}/moves`,
    postJson({ turnNumber, recordingId, creditId }),
  )
  return (await response.json()) as MatchMoveResult
}

export async function cancelMatch(id: string): Promise<MatchState> {
  const response = await request(`/api/matches/${encodeURIComponent(id)}/cancel`, {
    method: 'POST',
  })
  return (await response.json()) as MatchState
}
