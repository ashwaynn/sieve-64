import { useState, useEffect, useMemo } from 'react'
import { Chessboard } from 'react-chessboard'
import { Chess, validateFen } from 'chess.js'
import { useAnalysis } from './hooks/useAnalysis'
import { useProviders } from './hooks/useProviders'
import { Analysis } from './components/Analysis'
import './App.css'

// Shown until the user loads a position. It is not a legal chess position (no
// kings), so it renders as an empty board and Analyze stays disabled until a
// valid FEN is loaded.
const EMPTY_BOARD = '8/8/8/8/8/8/8/8 w - - 0 1'

function App() {
  // `position` is the board's base FEN (what gets analyzed); `fenInput` is the
  // editable text field. They diverge while typing, re-converge on a good Load.
  const [position, setPosition] = useState(EMPTY_BOARD)
  const [fenInput, setFenInput] = useState('')
  const [error, setError] = useState(null)
  // A non-error, informational note under the FEN box — e.g. loading a FEN that is
  // already the position on the board.
  const [info, setInfo] = useState(null)
  // True only while the position on the board came from a successful load. A failed
  // (invalid-FEN) load clears it, so Analyze re-disables until a valid position is
  // loaded again — even though the board still shows the last good position.
  const [positionReady, setPositionReady] = useState(false)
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

  const {
    data,
    analyzedFen,
    analyzedSelection,
    error: analysisError,
    loading,
    analyze,
  } = useAnalysis()

  // Available backends, fetched from the server. `selection` is the chosen
  // "provider:model" value ('' = nothing picked yet).
  const {
    providers,
    defaultSelection,
    loading: providersLoading,
    error: providersError,
  } = useProviders()
  const [selection, setSelection] = useState('')

  // Float the default's provider group to the top, so the pre-selected option
  // leads the list (without mutating the fetched array).
  const orderedProviders = useMemo(() => {
    if (!defaultSelection) return providers
    const i = providers.findIndex((g) => g.id === defaultSelection.provider)
    if (i <= 0) return providers
    const copy = providers.slice()
    const [group] = copy.splice(i, 1)
    copy.unshift(group)
    return copy
  }, [providers, defaultSelection])

  const totalCombos = useMemo(
    () => providers.reduce((n, g) => n + g.models.length, 0),
    [providers],
  )

  // Pick the initial selection once providers load: the configured default if any,
  // else the only combo when there's exactly one, else nothing — forcing the user
  // to choose when the choice is real (2+ combos, no default).
  useEffect(() => {
    if (providers.length === 0) return
    if (defaultSelection) {
      setSelection(`${defaultSelection.provider}:${defaultSelection.model}`)
    } else if (totalCombos === 1) {
      const only = providers.find((g) => g.models.length > 0)
      setSelection(`${only.id}:${only.models[0]}`)
    } else {
      setSelection('')
    }
  }, [providers, defaultSelection, totalCombos])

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
      setInfo(null)
      // A bad load makes the still-shown position stale to analyze — re-disable.
      setPositionReady(false)
      return
    }
    if (fen === position && positionReady) {
      // Already loaded AND still ready — tell the user rather than silently doing
      // nothing. If a prior invalid load cleared positionReady, fall through so
      // re-loading the original good position counts as a fresh load (no note,
      // Analyze re-enabled) instead of a confusing "already loaded" message.
      setInfo('This FEN matches the position already loaded.')
      setError(null)
      return
    }
    setError(null)
    setInfo(null)
    setPositionReady(true)
    setMoveIndex(-1)
    setPosition(fen)
  }

  // Analyze is meaningful only for a successfully loaded position with a model
  // picked, and only when the (position, model) pair differs from the one that
  // produced the current result — so changing the model re-enables Analyze for the
  // same position (e.g. comparing providers), while an unchanged pair stays
  // disabled. A failed load clears positionReady; a fresh valid load sets it again.
  const canAnalyze =
    positionReady &&
    selection !== '' &&
    (position !== analyzedFen || selection !== analyzedSelection)

  // When the on-screen result already came from the current position *and* model,
  // Analyze is disabled on purpose — say so plainly (and name the model) rather
  // than leaving the user to click "Load position" and meet its unrelated
  // "already loaded" note. The model label is the part of "provider:model" after
  // the first colon (a model id may itself contain colons).
  const alreadyAnalyzedBySelected =
    !!data &&
    selection !== '' &&
    position === analyzedFen &&
    selection === analyzedSelection
  const analyzedModelLabel = analyzedSelection
    ? analyzedSelection.slice(analyzedSelection.indexOf(':') + 1)
    : ''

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
              onFocus={(e) => e.target.select()}
              onMouseDown={(e) => {
                // Select the whole FEN on the click that focuses the box, so a
                // single backspace clears it. Prevent that click's default caret
                // placement (which would collapse the selection), then focus so
                // onFocus selects. Once focused, later clicks position the cursor.
                if (document.activeElement !== e.currentTarget) {
                  e.preventDefault()
                  e.currentTarget.focus()
                }
              }}
              placeholder="Paste a FEN here…"
              spellCheck={false}
            />
            <div className="provider-field">
              <div className="provider-field-head">
                <label htmlFor="provider">Analyzed by</label>
                {defaultSelection && (
                  <span
                    className="default-chip"
                    title={`Default model: ${defaultSelection.model}`}
                  >
                    Default · {defaultSelection.model}
                  </span>
                )}
              </div>
              <select
                id="provider"
                className="provider-select"
                value={selection}
                onChange={(e) => {
                  setSelection(e.target.value)
                  // Drop any stale "already loaded" note from a prior Load click so
                  // it can't linger across a model change and read as the reason
                  // Analyze is enabled/disabled.
                  setInfo(null)
                }}
                disabled={
                  providersLoading || !!providersError || totalCombos === 0
                }
              >
                {selection === '' && (
                  <option value="" disabled>
                    {providersLoading ? 'Loading models…' : 'Choose a model…'}
                  </option>
                )}
                {orderedProviders.map((group) => (
                  <optgroup key={group.id} label={group.name}>
                    {group.models.map((model) => (
                      <option
                        key={`${group.id}:${model}`}
                        value={`${group.id}:${model}`}
                      >
                        {model}
                      </option>
                    ))}
                  </optgroup>
                ))}
              </select>
              {providersError && (
                <p className="fen-error" role="alert">
                  Couldn’t load models: {providersError}
                </p>
              )}
            </div>
            <div className="fen-buttons">
              <button type="button" onClick={loadFen}>
                Load position
              </button>
              <button
                type="button"
                className="analyze-button"
                onClick={() => {
                  setInfo(null)
                  // selection is "provider:model"; the provider id has no colon,
                  // so split at the first one (a model id may contain others).
                  const sep = selection.indexOf(':')
                  const provider = selection.slice(0, sep)
                  const model = selection.slice(sep + 1)
                  analyze(position, provider, model)
                }}
                disabled={loading || !canAnalyze}
              >
                {loading ? 'Analyzing…' : 'Analyze position'}
              </button>
            </div>
            {error && (
              <p className="fen-error" role="alert">
                {error}
              </p>
            )}
            {info && (
              <p className="fen-info" role="status">
                {info}
              </p>
            )}
            {!error && !info && alreadyAnalyzedBySelected && (
              <p className="fen-info" role="status">
                The analysis shown is already {analyzedModelLabel}’s take on this
                position.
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
