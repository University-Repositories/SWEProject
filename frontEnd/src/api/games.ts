import { postJson, request } from './auth'
import type { GameState } from './generated/GameState'
import type { MoveResult } from './generated/MoveResult'

// Starts a solo game on a random opening song.
export async function startGame(): Promise<GameState> {
  const response = await request('/api/games', postJson({}))
  return (await response.json()) as GameState
}

export async function getGame(id: string): Promise<GameState> {
  const response = await request(`/api/games/${encodeURIComponent(id)}`)
  return (await response.json()) as GameState
}

// A rejected move still answers 200 with the rejection and the unchanged game.
export async function submitMove(
  id: string,
  recordingId: string,
  creditId: string,
): Promise<MoveResult> {
  const response = await request(
    `/api/games/${encodeURIComponent(id)}/moves`,
    postJson({ recordingId, creditId }),
  )
  return (await response.json()) as MoveResult
}

export async function endGame(id: string): Promise<GameState> {
  const response = await request(`/api/games/${encodeURIComponent(id)}/end`, { method: 'POST' })
  return (await response.json()) as GameState
}
