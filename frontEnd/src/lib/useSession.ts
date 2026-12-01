import { useCallback, useEffect, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { getCurrentUser } from '../api/auth'
import type { User } from '../api/generated/User'

// Loads the signed-in player. Pages that need a session send everyone else to the sign-in screen.
export function useSession() {
  const navigate = useNavigate()
  const [user, setUser] = useState<User | null>(null)
  const [loading, setLoading] = useState(true)

  const signIn = useCallback(() => {
    navigate('/', { replace: true, state: { signIn: true } })
  }, [navigate])

  useEffect(() => {
    let cancelled = false
    getCurrentUser()
      .then((current) => {
        if (cancelled) return
        setUser(current)
        setLoading(false)
        if (!current) signIn()
      })
      .catch(() => {
        if (cancelled) return
        setLoading(false)
        signIn()
      })
    return () => {
      cancelled = true
    }
  }, [signIn])

  return { user, loading, signIn }
}
