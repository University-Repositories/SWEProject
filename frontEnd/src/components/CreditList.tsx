import { useEffect, useRef, type KeyboardEvent } from 'react'
import type { Credit } from '../api/generated/Credit'
import './SongSearch.css'

export type CreditGroup = {
  creditId: string
  name: string
  roles: string[]
}

export type CreditListProps = {
  credits: Credit[]
  onSelectCredit?: (credit: CreditGroup) => void
  sharedCreditIds?: Set<string>
  creditUses?: Record<string, number>
  maxUses?: number
  disabled?: boolean
  autoFocusFirst?: boolean
  onEscape?: () => void
}

export function groupCreditsByPerson(credits: Credit[]): CreditGroup[] {
  const groups = new Map<string, CreditGroup>()
  for (const credit of credits) {
    const existing = groups.get(credit.creditId)
    if (existing) {
      if (!existing.roles.includes(credit.role)) {
        existing.roles.push(credit.role)
      }
    } else {
      groups.set(credit.creditId, {
        creditId: credit.creditId,
        name: credit.name,
        roles: [credit.role],
      })
    }
  }
  return [...groups.values()]
}

export function groupCreditsByRole(credits: Credit[]): Array<{ role: string; people: CreditGroup[] }> {
  const roleMap = new Map<string, Map<string, CreditGroup>>()
  for (const credit of credits) {
    let people = roleMap.get(credit.role)
    if (!people) {
      people = new Map<string, CreditGroup>()
      roleMap.set(credit.role, people)
    }
    const existing = people.get(credit.creditId)
    if (existing) {
      if (!existing.roles.includes(credit.role)) {
        existing.roles.push(credit.role)
      }
    } else {
      people.set(credit.creditId, {
        creditId: credit.creditId,
        name: credit.name,
        roles: [credit.role],
      })
    }
  }
  return [...roleMap.entries()].map(([role, people]) => ({
    role,
    people: [...people.values()],
  }))
}

export function CreditList({
  credits,
  onSelectCredit,
  sharedCreditIds,
  creditUses,
  maxUses = 3,
  disabled = false,
  autoFocusFirst = false,
  onEscape,
}: CreditListProps) {
  const groups = groupCreditsByPerson(credits)
  const roleSections = groupCreditsByRole(credits)
  const buttonsRef = useRef<Array<HTMLButtonElement | null>>([])

  useEffect(() => {
    if (!autoFocusFirst || !onSelectCredit || groups.length === 0) return
    const firstAvailable = groups.findIndex((g) => (creditUses?.[g.creditId] ?? 0) < maxUses)
    buttonsRef.current[firstAvailable >= 0 ? firstAvailable : 0]?.focus()
  }, [autoFocusFirst, onSelectCredit, groups, creditUses, maxUses])

  if (credits.length === 0) {
    return <p className="credit-list-empty">No credits listed for this recording.</p>
  }

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === 'Escape' && onEscape) {
      event.preventDefault()
      onEscape()
      return
    }
    if (!onSelectCredit || groups.length === 0) return

    const currentIndex = buttonsRef.current.findIndex((btn) => btn === document.activeElement)
    if (event.key === 'ArrowDown' || event.key === 'ArrowRight') {
      event.preventDefault()
      const next = currentIndex < 0 ? 0 : (currentIndex + 1) % groups.length
      buttonsRef.current[next]?.focus()
    } else if (event.key === 'ArrowUp' || event.key === 'ArrowLeft') {
      event.preventDefault()
      const prev = currentIndex <= 0 ? groups.length - 1 : currentIndex - 1
      buttonsRef.current[prev]?.focus()
    }
  }

  if (!onSelectCredit) {
    return (
      <div className="credit-role-groups">
        {roleSections.map((section) => (
          <div className="credit-role-group" key={section.role}>
            <h3 className="credit-role-heading">{section.role.toUpperCase()}</h3>
            <ul className="credit-role-list">
              {section.people.map((person) => (
                <li className="credit-role-chip" key={`${section.role}-${person.creditId}`}>
                  {person.name}
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    )
  }

  return (
    <div
      className="credit-select-list"
      role="group"
      aria-label="Song credits"
      onKeyDown={handleKeyDown}
    >
      {groups.map((group, index) => {
        const shared = sharedCreditIds?.has(group.creditId) ?? false
        const used = creditUses?.[group.creditId] ?? 0
        const usesLeft = Math.max(0, maxUses - used)
        const isUsedUp = creditUses !== undefined && usesLeft === 0

        return (
          <button
            key={group.creditId}
            ref={(el) => {
              buttonsRef.current[index] = el
            }}
            type="button"
            className={`credit-option${shared ? ' credit-option--shared' : ''}${isUsedUp ? ' credit-option--used-up' : ''}`}
            disabled={disabled || isUsedUp}
            onClick={() => onSelectCredit(group)}
          >
            <span className="credit-option-header">
              <span className="credit-option-name">{group.name}</span>
              {isUsedUp ? (
                <span className="credit-badge credit-badge--used-up">USED UP</span>
              ) : shared ? (
                <span className="credit-badge credit-badge--shared">SHARED</span>
              ) : null}
            </span>
            <span className="credit-option-meta">
              {group.roles.join(', ')}
              {creditUses !== undefined ? ` · ${usesLeft}/${maxUses} left` : ''}
            </span>
          </button>
        )
      })}
    </div>
  )
}
