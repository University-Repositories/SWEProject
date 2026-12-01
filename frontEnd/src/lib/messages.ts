import { ApiRequestError } from '../api/auth'
import type { MoveRejectionCode } from '../api/generated/MoveRejectionCode'

export const MAX_USES = 3

export function rejectionMessage(code: MoveRejectionCode, previousTitle: string): string {
  switch (code) {
    case 'SONG_ALREADY_PLAYED':
      return 'That song is already in the chain. Pick a different one.'
    case 'CREDIT_NOT_ON_PREVIOUS_SONG':
      return `That credit isn't on “${previousTitle}”, so it can't link the two songs.`
    case 'CREDIT_NOT_ON_SUBMITTED_SONG':
      return "That credit isn't on the song you picked."
    case 'CREDIT_EXHAUSTED':
      return `That credit has already been used ${MAX_USES} times in this chain.`
  }
}

export function errorMessage(error: unknown): string {
  if (!(error instanceof ApiRequestError)) {
    return 'Could not reach the server. Check your connection and try again.'
  }
  const code = error.body?.error.code
  const field = error.body?.error.field
  switch (code) {
    case 'UNAUTHENTICATED':
      return 'Your session ended. Sign in again.'
    case 'NOT_YOUR_TURN':
      return "It's not your turn yet."
    case 'STALE_TURN':
      return 'That turn already ended, so the board was refreshed.'
    case 'TURN_TAKEN':
      return 'Another move was saved first, so the board was refreshed.'
    case 'GAME_ENDED':
      return 'This game has already ended.'
    case 'MATCH_FULL':
      return 'That match already has two players.'
    case 'ALREADY_IN_MATCH':
      return "You're already in a match. Finish or cancel it first."
    case 'NOT_FOUND':
      return field === 'inviteCode' ? 'No waiting match has that code.' : 'That was not found.'
    case 'FORBIDDEN':
      return "You don't have access to that."
    case 'VALIDATION_FAILED':
      if (field === 'inviteCode') return 'Invite codes are 6 letters and numbers.'
      if (field === 'displayName') return 'Display name must be 1 to 30 characters.'
      if (field === 'bio') return 'Bio must be 160 characters or fewer.'
      if (field === 'explanation') return 'Add a short explanation (up to 500 characters).'
      return 'Some of that input was not valid.'
    default:
      return 'Something went wrong. Try again.'
  }
}

export function isUnauthenticated(error: unknown): boolean {
  return error instanceof ApiRequestError && error.status === 401
}
