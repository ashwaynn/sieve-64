// Renders the analysis as: a cross-line summary on top, then two sub-columns —
// the left lists every line's moves (SAN chips), the right shows the coach prose
// of the currently selected line. The response arrays are parallel and
// equal-length: line_explanations[i] describes moves[i].
//
// Moves and line headers are buttons; App owns the navigation state and this
// component only reflects it (highlight) and reports clicks back up.
// Put each sentence on its own line: break at whitespace that follows sentence
// punctuation and precedes a capital letter. This deliberately spares the dots in
// evals (+0.33), move numbers (1.e4), and abbreviations (e.g.) — none of which
// have a space + capital right after the dot. Rendered with white-space: pre-line.
const perSentenceLines = (text) =>
  text.replace(/(?<=[.!?])\s+(?=[A-Z])/g, '\n\n')

export function Analysis({
  data,
  selectedLine,
  currentMove,
  toMove,
  onSelectMove,
  onSelectLine,
}) {
  if (!data) return null

  const { summary, line_explanations, moves, evals } = data

  return (
    <div className="analysis-panel">
      <div className="summary">
        <div className="summary-header">Summary</div>
        <p>{perSentenceLines(summary)}</p>
      </div>

      <div className="analysis-cols">
        <div className="moves-column">
          <p className="nav-hint">Click a move, then use ← and → to step.</p>
          <ol className="line-list">
            {line_explanations.map((_, i) => (
              <li
                key={i}
                className={i === selectedLine ? 'line line--selected' : 'line'}
              >
                <div className="line-top">
                  <button
                    type="button"
                    className="line-header"
                    onClick={() => onSelectLine(i)}
                  >
                    Line {i + 1}
                  </button>
                  <span
                    className={`line-eval line-eval--${
                      toMove === 'b' ? 'black' : 'white'
                    }`}
                  >
                    {evals[i]}
                  </span>
                </div>
                <div className="line-moves">
                  {moves[i].map((san, j) => {
                    const isCurrent = i === selectedLine && j === currentMove
                    return (
                      <button
                        key={j}
                        type="button"
                        className={isCurrent ? 'move move--current' : 'move'}
                        onClick={() => onSelectMove(i, j)}
                      >
                        {san}
                      </button>
                    )
                  })}
                </div>
              </li>
            ))}
          </ol>
        </div>

        <div className="prose-column">
          <div className="line-header">Line {selectedLine + 1}</div>
          <p className="line-explanation">
            {perSentenceLines(line_explanations[selectedLine])}
          </p>
        </div>
      </div>
    </div>
  )
}
