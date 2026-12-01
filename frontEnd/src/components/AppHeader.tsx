import { Link, NavLink, useNavigate } from 'react-router-dom'
import { logout } from '../api/auth'
import type { User } from '../api/generated/User'

export function AppHeader({ user }: { user: User | null }) {
  const navigate = useNavigate()

  async function handleLogout() {
    try {
      await logout()
    } finally {
      navigate('/', { replace: true })
    }
  }

  return (
    <header className="app-header">
      <Link className="app-brand" to="/" aria-label="Beat4Beat home">
        <span className="app-brand-mark" aria-hidden="true" />
        Beat4Beat
      </Link>
      <nav className="app-nav" aria-label="Main navigation">
        <NavLink to="/" end>
          Play
        </NavLink>
        <NavLink to="/search">Catalog</NavLink>
        {user && <NavLink to={`/profile/${encodeURIComponent(user.username)}`}>Profile</NavLink>}
        {user?.role === 'moderator' && <NavLink to="/moderation">Moderator</NavLink>}
        {user && (
          <>
            <span className="app-user">{user.displayName ?? user.username}</span>
            <button className="app-logout" type="button" onClick={() => void handleLogout()}>
              Log out
            </button>
          </>
        )}
      </nav>
    </header>
  )
}
