/**
 * Schematic elevation of the query pipeline for the search-page hero.
 *
 * Drawn in the technical-drawing language of the redesign: hairline strokes,
 * ruler ticks, small mono annotations, no fills except the brand accent. It is
 * a real elevation (records -> inverted index -> ranked list -> verdict), not
 * decoration, and every label states a measured or structural fact.
 *
 * Two variants, swapped by CSS (the page stylesheet owns the breakpoint):
 * - `--wide`:  the full elevation for desktop widths.
 * - `--narrow`: a stacked section drawing for phones; fine print is omitted
 *   rather than shrunk, so every label stays legible at 360px.
 *
 * Accessibility: each SVG is one image with `role="img"`, an `aria-label`
 * (the accessible name; no `<title>`, which browsers render as a hover
 * tooltip) and a `<desc>` (the longer explanation). Geometry is `aria-hidden`
 * through the image role itself, and no marker ids are used, so the two
 * variants can coexist in the DOM without duplicate-id conflicts.
 */

/** Inverted-index post heights, in drawing units; one post is accent-filled. */
const POST_HEIGHTS = [38, 54, 46, 74, 62, 90, 70, 52, 82, 60, 48, 68, 42] as const

/** Ranked-list bar widths, widest first. */
const RANK_WIDTHS = [168, 140, 114, 90, 68] as const

/** Ruler ticks along the ground line, every 46 units. */
const RULER_TICKS = Array.from({ length: 24 }, (_, index) => 32 + index * 46)

/** Narrow stacked posts: x offset, height. */
const NARROW_POSTS = [16, 24, 20, 32, 28, 38, 30, 22, 34, 26] as const

/** Narrow ranked bars: width, top offset from the stage baseline. */
const NARROW_RANKS = [
  [170, -40],
  [140, -29],
  [112, -18],
  [86, -7],
] as const

/** Shared accessible descriptions, one per drawing variant. */
const WIDE_TITLE = 'TrialScope query pipeline'
const WIDE_DESC =
  'Technical elevation: 9,000 trial records feed an inverted index, BM25F ' +
  'ranking orders the matches in a measured 4.1 ms median query, and ' +
  'eligibility criteria produce a verdict.'
const NARROW_TITLE = 'TrialScope query pipeline, compact'
const NARROW_DESC =
  'Four stacked stages with their measured figures: 9,000 trial records, ' +
  'inverted index, ranked list at a 4.1 ms median query, and eligibility ' +
  'verdict.'

/** A mono stage kicker plus its display-face name. */
function StageLabel({
  x,
  y,
  kicker,
  name,
}: {
  x: number
  y: number
  kicker: string
  name: string
}) {
  return (
    <>
      <text x={x} y={y} className="pipeline-kicker">
        {kicker}
      </text>
      <text x={x} y={y + 20} className="pipeline-name">
        {name}
      </text>
    </>
  )
}

/** Horizontal flow arrow with an open (unfilled) head and a mono label. */
function FlowArrow({
  x1,
  x2,
  y,
  label,
}: {
  x1: number
  x2: number
  y: number
  label: string
}) {
  return (
    <g>
      <path
        d={`M${x1} ${y} H${x2 - 6}`}
        className="pipeline-line pipeline-draw"
        fill="none"
        pathLength={1}
      />
      <path
        d={`M${x2 - 6} ${y - 5} L${x2} ${y} L${x2 - 6} ${y + 5}`}
        className="pipeline-line pipeline-draw"
        fill="none"
        pathLength={1}
      />
      <text
        x={(x1 + x2) / 2}
        y={y - 10}
        textAnchor="middle"
        className="pipeline-note"
      >
        {label}
      </text>
    </g>
  )
}

/** Full-width elevation for desktop. */
function WideDiagram() {
  return (
    <svg
      className="pipeline-diagram pipeline--wide"
      viewBox="0 0 1160 306"
      role="img"
      aria-label={WIDE_TITLE}
      xmlns="http://www.w3.org/2000/svg"
    >
      <desc>{WIDE_DESC}</desc>

      {/* Stage 01: records as a stack of sheets standing on the ground line. */}
      <StageLabel x={56} y={40} kicker="01 / RECORDS" name="Trial records" />
      <g className="pipeline-line">
        <rect x={84} y={116} width={112} height={58} />
        <rect x={70} y={130} width={112} height={58} />
        <rect x={56} y={144} width={112} height={58} />
      </g>
      <g className="pipeline-line pipeline-line--faint">
        <path d="M64 158 H156" />
        <path d="M64 170 H156" />
        <path d="M64 182 H156" />
      </g>

      {/* Stage 02: inverted index as postings of varying height. */}
      <StageLabel
        x={356}
        y={40}
        kicker="02 / INVERTED INDEX"
        name="Inverted index"
      />
      {POST_HEIGHTS.map((height, index) => (
        <rect
          key={`post-${index}`}
          x={358 + index * 17}
          y={206 - height}
          width={5}
          height={height}
          className={
            index === 5
              ? 'pipeline-bar pipeline-bar--accent'
              : 'pipeline-bar'
          }
        />
      ))}

      {/* Stage 03: ranked list as a descending bar chart. */}
      <StageLabel x={664} y={40} kicker="03 / RANK" name="Ranked list" />
      {RANK_WIDTHS.map((width, index) => (
        <g key={`rank-${index}`}>
          <rect
            x={664}
            y={118 + index * 18}
            width={width}
            height={9}
            className={index === 0 ? 'pipeline-bar pipeline-bar--accent' : 'pipeline-bar'}
          />
          <text
            x={664 + width + 10}
            y={126 + index * 18}
            className="pipeline-rank"
          >
            {index + 1}
          </text>
        </g>
      ))}

      {/* Stage 04: the verdict gate, with the eligibility check inside. */}
      <StageLabel x={944} y={40} kicker="04 / VERDICT" name="Verdict" />
      <g className="pipeline-line">
        <path d="M940 118 H1050" />
        <path d="M948 118 V206" />
        <path d="M1042 118 V206" />
      </g>
      <path
        d="M980 158 L1000 178 L1028 136"
        className="pipeline-check"
        fill="none"
      />
      <rect
        x={991}
        y={198}
        width={8}
        height={8}
        className="pipeline-fill"
      />

      {/* Flow between stages. */}
      <FlowArrow x1={196} x2={336} y={172} label="INDEX" />
      <FlowArrow x1={588} x2={644} y={172} label="BM25F" />
      <FlowArrow x1={872} x2={928} y={172} label="CRITERIA" />

      {/* Ground line and ruler ticks. */}
      <path d="M32 206 H1128" className="pipeline-line" fill="none" />
      {RULER_TICKS.map((x, index) => (
        <path
          key={x}
          d={`M${x} 206 v${index % 5 === 0 ? 10 : 5}`}
          className="pipeline-tick"
          fill="none"
        />
      ))}

      {/* Dimension callouts: each measured figure is tied to its stage by a
          leader, so the number reads as part of the drawing, not a caption. */}
      <g className="pipeline-leader">
        <path d="M112 206 V224" />
        <path d="M462 206 V224" />
        <path d="M736 206 V224" />
        <path d="M995 206 V224" />
      </g>
      <g className="pipeline-fine">
        <text x={112} y={238} textAnchor="middle" className="pipeline-note pipeline-note--key">
          9,000 RECORDS
        </text>
        <text x={462} y={238} textAnchor="middle" className="pipeline-note">
          21.2 MB · POSITIONS
        </text>
        <text x={736} y={238} textAnchor="middle" className="pipeline-note pipeline-note--key">
          P50 4.1 MS
        </text>
        <text x={995} y={238} textAnchor="middle" className="pipeline-note">
          INCLUSION + EXCLUSION
        </text>
      </g>

      {/* Drawing footer: title block only; the page prints the figure label. */}
      <path d="M32 270 H1128" className="pipeline-tick" fill="none" />
      <g className="pipeline-line">
        <rect x={948} y={270} width={180} height={30} />
      </g>
      <text x={958} y={284} className="pipeline-note">
        TRIALSCOPE · PIPELINE
      </text>
      <text x={958} y={294} className="pipeline-note">
        SNAPSHOT 2026-12-06
      </text>
    </svg>
  )
}

/** Stacked section drawing for phones; no fine print, labels stay 15px. */
function NarrowDiagram() {
  return (
    <svg
      className="pipeline-diagram pipeline--narrow"
      viewBox="0 0 360 540"
      role="img"
      aria-label={NARROW_TITLE}
      xmlns="http://www.w3.org/2000/svg"
    >
      <desc>{NARROW_DESC}</desc>

      {/* Datum rail on the left, with a tick at each stage base. */}
      <path d="M26 56 V470" className="pipeline-line" fill="none" />
      {[124, 236, 348, 460].map((base) => (
        <path
          key={base}
          d={`M18 ${base} H36`}
          className="pipeline-line"
          fill="none"
        />
      ))}

      {/* 01 records */}
      <StageLabel x={48} y={54} kicker="01 / RECORDS" name="Trial records" />
      <g className="pipeline-line">
        <rect x={56} y={84} width={96} height={30} />
        <rect x={44} y={94} width={96} height={30} />
      </g>
      <g className="pipeline-line pipeline-line--faint">
        <path d="M52 100 H132" />
        <path d="M52 107 H132" />
        <path d="M52 114 H132" />
      </g>

      {/* 02 inverted index */}
      <StageLabel
        x={48}
        y={166}
        kicker="02 / INVERTED INDEX"
        name="Inverted index"
      />
      {NARROW_POSTS.map((height, index) => (
        <rect
          key={`post-${index}`}
          x={48 + index * 13}
          y={236 - height}
          width={4}
          height={height}
          className={
            index === 5
              ? 'pipeline-bar pipeline-bar--accent'
              : 'pipeline-bar'
          }
        />
      ))}

      {/* 03 ranked list */}
      <StageLabel x={48} y={278} kicker="03 / RANK" name="Ranked list" />
      {NARROW_RANKS.map(([width, offset], index) => (
        <rect
          key={`narrow-rank-${index}`}
          x={48}
          y={348 + offset}
          width={width}
          height={6}
          className={index === 0 ? 'pipeline-bar pipeline-bar--accent' : 'pipeline-bar'}
        />
      ))}

      {/* 04 verdict */}
      <StageLabel x={48} y={390} kicker="04 / VERDICT" name="Verdict" />
      <g className="pipeline-line">
        <path d="M230 426 H324" />
        <path d="M238 426 V460" />
        <path d="M316 426 V460" />
      </g>
      <path
        d="M258 448 L272 460 L296 432"
        className="pipeline-check"
        fill="none"
      />

      {/* Stage bases. */}
      {[124, 236, 348, 460].map((base) => (
        <path
          key={`base-${base}`}
          d={`M44 ${base} H336`}
          className="pipeline-line"
          fill="none"
        />
      ))}

      {/* Flow arrows on the right rail: the sections read top to bottom even
          though each stage is a separate drawing. */}
      {[132, 244, 356].map((y) => (
        <g key={`flow-${y}`} className="pipeline-line">
          <path d={`M340 ${y} V${y + 22}`} className="pipeline-draw" pathLength={1} />
          <path
            d={`M335 ${y + 17} L340 ${y + 22} L345 ${y + 17}`}
            className="pipeline-draw"
            pathLength={1}
          />
        </g>
      ))}

      {/* Measured annotations sit beside their stage, never shrunk into it. */}
      <g className="pipeline-annotations">
        <text x={196} y={112} className="pipeline-note pipeline-note--key">
          9,000 RECORDS
        </text>
        <text x={196} y={210} className="pipeline-note">
          21.2 MB · POSITIONS
        </text>
        <text x={236} y={336} className="pipeline-note pipeline-note--key">
          P50 4.1 MS
        </text>
      </g>

      <path d="M26 486 H336" className="pipeline-tick" fill="none" />
      <text x={48} y={504} className="pipeline-note">
        INCLUSION + EXCLUSION
      </text>
      <text x={210} y={504} className="pipeline-note">
        TRIALSCOPE · PIPELINE
      </text>
      <text x={210} y={518} className="pipeline-note">
        SNAPSHOT 2026-12-06
      </text>
    </svg>
  )
}

/** The two schematic variants; the page stylesheet shows one at a time. */
export function PipelineDiagram() {
  return (
    <div className="pipeline-figure" data-reveal="draw">
      <WideDiagram />
      <NarrowDiagram />
    </div>
  )
}
