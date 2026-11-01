import { useState, useEffect } from 'react'

// Fetches the backend's configured provider+model combinations once on mount, so
// the selector is built from what is actually available rather than a hardcoded
// guess. Returns the grouped providers, the default selection (or null), and the
// load state. The backend is the single source of truth for which models exist.
export function useProviders() {
  const [providers, setProviders] = useState([])
  const [defaultSelection, setDefaultSelection] = useState(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState(null)

  useEffect(() => {
    // Guard against a state update after unmount (dev StrictMode runs effects
    // twice, and the fetch may resolve after the first cleanup).
    let cancelled = false

    const load = async () => {
      try {
        // Relative path: same origin as the page, so the Vite dev proxy forwards
        // it to the backend (localhost:8080) with no CORS involved.
        const res = await fetch('/providers')
        if (!res.ok) {
          const message = await res.text()
          throw new Error(message || `Request failed (${res.status})`)
        }
        const data = await res.json()
        if (cancelled) return
        setProviders(data.providers ?? [])
        setDefaultSelection(data.default ?? null)
      } catch (err) {
        if (!cancelled) setError(err.message ?? 'Failed to load providers')
      } finally {
        if (!cancelled) setLoading(false)
      }
    }

    load()
    return () => {
      cancelled = true
    }
  }, [])

  return { providers, defaultSelection, loading, error }
}
