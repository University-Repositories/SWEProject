import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { BrowserRouter, Navigate, Route, Routes } from 'react-router-dom'
import Home from './Home'
import MatchPage from './MatchPage'
import ModerationPage from './ModerationPage'
import ProfilePage from './ProfilePage'
import SearchPage from './SearchPage'
import SoloGamePage from './SoloGamePage'
import './index.css'

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <BrowserRouter>
      <Routes>
        <Route path="/" element={<Home />} />
        <Route path="/solo/:id" element={<SoloGamePage />} />
        <Route path="/match/:id" element={<MatchPage />} />
        <Route path="/profile/:username" element={<ProfilePage />} />
        <Route path="/search" element={<SearchPage />} />
        <Route path="/moderation" element={<ModerationPage />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </BrowserRouter>
  </StrictMode>,
)
