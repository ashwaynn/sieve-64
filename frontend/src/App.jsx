import { useState, useEffect, useMemo } from 'react'
import { Chessboard } from 'react-chessboard'
import { Chess, validateFen, DEFAULT_POSITION } from 'chess.js'
import { useAnalysis } from './hooks/useAnalysis'
import { Analysis } from './components/Analysis'
import './App.css'

function App() {
  // `position` is the board's base FEN (what gets analyzed); `fenInput` is the
  // editable text field. They diverge while typing, re-converge on a good Load.
  const [position, setPosition] = useState(DEFAULT_POSITION)
  const [fenInput, setFenInput] = useState(DEFAULT_POSITION)
  const [error, setError] = useState(null)
  // Whether the FEN editor + buttons are collapsed (auto-collapses on analyze).
  const [controlsCollapsed, setControlsCollapsed] = useState(false)
  // Seconds elapsed during the current analysis — live feedback that the request
  // is still working (Claude calls take a few seconds).
  const [elapsed, setElapsed] = useState(0)

  // Theme: a saved choice wins, otherwise start from the OS preference. Once set
  // we stamp [data-theme] on <html> (CSS reads it) and remember it.
  const [theme, setTheme] = useState(() => {
    const saved = localStorage.getItem('theme')
    if (saved === 'light' || saved === 'dark') return saved
    return window.matchMedia('(prefers-color-scheme: dark)').matches
      ? 'dark'
      : 'light'
  })

  useEffect(() => {
    document.documentElement.dataset.theme = theme
    localStorage.setItem('theme', theme)
  }, [theme])

  const toggleTheme = () =>
    setTheme((t) => (t === 'dark' ? 'light' : 'dark'))

  const { data, analyzedFen, error: analysisError, loading, analyze } =
    useAnalysis()

  // Navigation state. `selectedLine` drives which line's prose shows and which
  // line the moves/arrows walk (default 0 = Line 1). `moveIndex` is how far into
  // it we've stepped; -1 means "not navigating", so the board shows the base
  // position and ← can walk back to it. The board FEN is derived from these.
  const [selectedLine, setSelectedLine] = useState(0)
  const [moveIndex, setMoveIndex] = useState(-1)

  // A fresh analysis resets to Line 1, un-navigated.
  useEffect(() => {
    setSelectedLine(0)
    setMoveIndex(-1)
  }, [data])

  // Collapse the position controls once an analysis is underway, keeping focus on
  // the board and the explanation; the toggle re-expands them.
  useEffect(() => {
    if (loading) setControlsCollapsed(true)
  }, [loading])

  // Tick a seconds counter while an analysis is in flight, reset each time one
  // starts. A 250ms tick keeps the whole-second display prompt without drift.
  useEffect(() => {
    if (!loading) return
    setElapsed(0)
    const start = Date.now()
    const id = setInterval(() => {
      setElapsed(Math.floor((Date.now() - start) / 1000))
    }, 250)
    return () => clearInterval(id)
  }, [loading])

  // Arrow keys step through the selected line. Ignored while typing in a field
  // so they still move the text cursor there; clamped to [-1 .. lastMove].
  useEffect(() => {
    if (!data) return
    const line = data.moves[selectedLine]
    if (!line) return
    const lastIndex = line.length - 1
    const onKey = (e) => {
      const tag = e.target.tagName
      if (tag === 'INPUT' || tag === 'TEXTAREA') return
      if (e.key === 'ArrowRight') {
        e.preventDefault()
        setMoveIndex((i) => Math.min(i + 1, lastIndex))
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault()
        setMoveIndex((i) => Math.max(i - 1, -1))
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [selectedLine, data])

  // The position on the board: while navigating (moveIndex >= 0), the selected
  // line replayed (SAN from the analyzed FEN) up to the current move; otherwise
  // the plain base position (the live board / the analyzed snapshot).
  const boardFen = useMemo(() => {
    if (moveIndex < 0 || !data || !analyzedFen) return position
    try {
      const chess = new Chess(analyzedFen)
      const line = data.moves[selectedLine]
      for (let k = 0; k <= moveIndex; k++) chess.move(line[k])
      return chess.fen()
    } catch {
      return analyzedFen
    }
  }, [moveIndex, selectedLine, data, analyzedFen, position])

  // Orientation follows the base position's side to move: a Black-to-move position
  // is shown from Black's perspective. Fixed to the base position, so it doesn't
  // flip on every ply while navigating a line.
  const boardOrientation = useMemo(() => {
    try {
      return new Chess(position).turn() === 'b' ? 'black' : 'white'
    } catch {
      return 'white'
    }
  }, [position])

  // The side to move in the analyzed position — colors each line's eval pill.
  const analyzedTurn = useMemo(() => {
    if (!analyzedFen) return 'w'
    try {
      return new Chess(analyzedFen).turn()
    } catch {
      return 'w'
    }
  }, [analyzedFen])

  // Click a move chip: select its line and step the board to that move.
  const selectMove = (lineIndex, moveIdx) => {
    setSelectedLine(lineIndex)
    setMoveIndex(moveIdx)
  }

  // Click a line header: show its prose but leave the board at the base position.
  const selectLine = (lineIndex) => {
    setSelectedLine(lineIndex)
    setMoveIndex(-1)
  }

  const loadFen = () => {
    const fen = fenInput.trim()
    const result = validateFen(fen)
    if (!result.ok) {
      // Client-side UX check only; the backend re-validates every FEN it receives.
      setError(result.error ?? 'Invalid FEN')
      return
    }
    setError(null)
    setMoveIndex(-1)
    setPosition(fen)
  }

  const resetToStart = () => {
    setFenInput(DEFAULT_POSITION)
    setPosition(DEFAULT_POSITION)
    setMoveIndex(-1)
    setError(null)
  }

  return (
    <main className="app">
      <header className="app-header">
        <h1>Sieve 64</h1>
        <button
          type="button"
          className="theme-toggle"
          onClick={toggleTheme}
          aria-label={
            theme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode'
          }
        >
          {theme === 'dark' ? '☀️' : '🌙'}
        </button>
      </header>

      <div className="workspace">
        <div className="setup">
          <div
            className={`fen-controls${controlsCollapsed ? ' collapsed' : ''}`}
          >
            <div className="fen-controls-head">
              <label htmlFor="fen">Position (FEN)</label>
              <button
                type="button"
                className="collapse-toggle"
                onClick={() => setControlsCollapsed((c) => !c)}
                aria-expanded={!controlsCollapsed}
                aria-label={
                  controlsCollapsed
                    ? 'Expand position controls'
                    : 'Collapse position controls'
                }
              >
                {controlsCollapsed ? '❯' : '❮'}
              </button>
            </div>
            <textarea
              id="fen"
              className="fen-input"
              rows={4}
              value={fenInput}
              onChange={(e) => setFenInput(e.target.value)}
              spellCheck={false}
            />
            <div className="fen-buttons">
              <button type="button" onClick={loadFen}>
                Load position
              </button>
              <button type="button" onClick={resetToStart}>
                Reset to start
              </button>
              <button
                type="button"
                className="analyze-button"
                onClick={() => analyze(position)}
                disabled={loading}
              >
                {loading ? 'Analyzing…' : 'Analyze position'}
              </button>
            </div>
            {error && (
              <p className="fen-error" role="alert">
                {error}
              </p>
            )}
          </div>

          <div className="board">
            <Chessboard
              options={{
                id: 'sieve64-board',
                position: boardFen,
                boardOrientation,
                allowDragging: false,
                animationDurationInMs: 220,
              }}
            />
          </div>
        </div>

        <div className="analysis" aria-live="polite">
          {loading && (
            <p className="analysis-status">
              Analyzing position… <span className="elapsed">{elapsed}s</span>
            </p>
          )}
          {analysisError && (
            <p className="analysis-error" role="alert">
              {analysisError}
            </p>
          )}
          {!data && !loading && !analysisError && (
            <p className="analysis-empty">
              Load a position and click “Analyze position” to see the engine's
              top lines explained.
            </p>
          )}
          {data && (
            <Analysis
              data={data}
              selectedLine={selectedLine}
              currentMove={moveIndex}
              toMove={analyzedTurn}
              onSelectMove={selectMove}
              onSelectLine={selectLine}
            />
          )}
        </div>
      </div>
    </main>
  )
}

export default App
