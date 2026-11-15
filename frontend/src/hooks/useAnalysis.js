import { useState, useCallback } from 'react'

// Owns the POST /analyze round-trip and its three UI states (loading / error /
// data), so the component never touches fetch directly. `analyze(fen)` is called
// with a FEN the backend then re-validates and explains.
export function useAnalysis() {
  const [data, setData] = useState(null)
  // The FEN that produced `data`, kept in lockstep with it: move navigation
  // replays each line's SAN from here, not from the (possibly edited) live board.
  const [analyzedFen, setAnalyzedFen] = useState(null)
  // The "provider:model" that produced `data`, tracked alongside `analyzedFen` so
  // the UI can re-enable Analyze when the model changes even though the position
  // (and thus the FEN) hasn't — running the same position through another model.
  const [analyzedSelection, setAnalyzedSelection] = useState(null)
  const [error, setError] = useState(null)
  const [loading, setLoading] = useState(false)

  const analyze = useCallback(async (fen, provider, model) => {
    setLoading(true)
    setError(null)
    setData(null)
    setAnalyzedFen(null)
    setAnalyzedSelection(null)
    try {
      // Relative path: same origin as the page, so the Vite dev proxy forwards
      // it to the backend (localhost:8080) with no CORS involved.
      const res = await fetch('/analyze', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ fen, provider, model }),
      })
      if (!res.ok) {
        // Backend errors are plain text, not JSON (400 = bad FEN, 500 = pipeline
        // failure) — read them as text so the real message reaches the user.
        const message = await res.text()
        throw new Error(message || `Request failed (${res.status})`)
      }
      setData(await res.json())
      setAnalyzedFen(fen)
      setAnalyzedSelection(`${provider}:${model}`)
    } catch (err) {
      setError(err.message ?? 'Analysis failed')
    } finally {
      setLoading(false)
    }
  }, [])

  return { data, analyzedFen, analyzedSelection, error, loading, analyze }
}
