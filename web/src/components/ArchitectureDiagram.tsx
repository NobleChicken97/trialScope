/**
 * Architecture diagram for the About page (PRD section 7.8).
 *
 * Inline SVG in the same technical-drawing language as the hero pipeline and
 * the eligibility schematics: hairline strokes, square nodes with an opaque
 * surface fill, uppercase mono metadata and a single accent marker on the
 * serving node. The online request path runs left to right on the top row and
 * continues on the second row; the offline evaluation loop is a separate
 * dashed group so it is not mistaken for serving code.
 *
 * Paint order: rules, the offline enclosure and arrows are drawn BEFORE the
 * node groups, so opaque node boxes always cover connector ends and nothing
 * runs through a box interior.
 *
 * Two variants are in the DOM and swapped by CSS: the full elevation for
 * desktop widths and a stacked drawing for narrow screens. The compact
 * drawing drops the detailed offline bench to one ruled note instead of
 * shrinking 9px labels to unreadability.
 *
 * Accessibility: each SVG is one image (`role="img"`) named by `aria-label`
 * (no `<title>` tooltip) with a `<desc>` that carries the full pipeline
 * sentence. Every box also has a visible text label.
 */

type NodeTone = 'default' | 'accent' | 'muted'

type DiagramNodeProps = {
  x: number
  y: number
  width: number
  height: number
  label: string
  detail?: readonly string[]
  tone?: NodeTone
}

function DiagramNode({
  x,
  y,
  width,
  height,
  label,
  detail = [],
  tone = 'default',
}: DiagramNodeProps) {
  return (
    <g className={`arch-node arch-node--${tone}`}>
      <rect x={x} y={y} width={width} height={height} rx={0} />
      {tone === 'accent' && (
        <rect
          x={x + width - 14}
          y={y + 12}
          width={5}
          height={5}
          className="arch-node__mark"
        />
      )}
      <text x={x + 14} y={y + 26} className="arch-label">
        {label}
      </text>
      {detail.map((line, index) => (
        <text
          key={`${line}-${index}`}
          x={x + 14}
          y={y + 44 + index * 14}
          className="arch-detail"
        >
          {line}
        </text>
      ))}
    </g>
  )
}

type ArrowProps = {
  d: string
  dashed?: boolean
  markerId?: string
}

function Arrow({ d, dashed = false, markerId = 'arch-arrowhead' }: ArrowProps) {
  return (
    <g className="arch-arrow">
      <path
        d={d}
        markerEnd={`url(#${markerId})`}
        className={
          dashed ? 'arch-line arch-line--dashed' : 'arch-line schematic-draw'
        }
        pathLength={dashed ? undefined : 1}
      />
    </g>
  )
}

const DIAGRAM_LABEL =
  'TrialScope architecture: ClinicalTrials.gov trials flow through ingest ' +
  'and a document store to the NLP and eligibility parser, then through ' +
  'the index builder to the query server (BM25F, WAND/BMW, reranker) and ' +
  'the web UI. Offline, an evaluation harness scores the engine on BEIR ' +
  'collections against an Anserini/Lucene BM25 baseline.'

const COMPACT_LABEL =
  'TrialScope architecture, compact: ClinicalTrials.gov flows through ingest, ' +
  'the document store, the NLP and eligibility parser, the index builder, ' +
  'the query server and the web UI. The offline evaluation loop runs ' +
  'separately from the request path.'

/** Full architecture elevation for desktop widths. */
function WideArchitecture() {
  return (
    <svg
      className="architecture-diagram architecture--wide"
      role="img"
      aria-label={DIAGRAM_LABEL}
      viewBox="0 0 960 540"
      xmlns="http://www.w3.org/2000/svg"
    >
      <desc>{DIAGRAM_LABEL}</desc>
      <defs>
        <marker
          id="arch-arrowhead"
          viewBox="0 0 10 10"
          refX="9"
          refY="5"
          markerWidth="8"
          markerHeight="8"
          orient="auto-start-reverse"
        >
          <path d="M 0 1 L 9 5 L 0 9" className="arch-arrowhead" />
        </marker>
      </defs>

      {/* Rules, enclosure and connectors paint before the opaque nodes. */}
      <path d="M40 42 H920" className="arch-line arch-line--faint" />

      <g className="arch-offline">
        <rect x={40} y={352} width={880} height={134} rx={0} />
        <text x={56} y={376} className="arch-group-label">
          Offline evaluation loop (not on the request path)
        </text>
      </g>

      {/* Online request path, row 1: registry data to parsed rules. */}
      <Arrow d="M240 102 H268" />
      <Arrow d="M448 102 H476" />
      <Arrow d="M641 102 H669" />
      {/* Parser output wraps around to the index builder on row 2. */}
      <Arrow d="M795 140 V180 H135 V216" />
      {/* Row 2 connectors. */}
      <Arrow d="M230 264 H280" />
      <Arrow d="M610 264 H670" />
      {/* Offline evaluation connectors. */}
      <Arrow d="M290 430 H350" dashed />
      <Arrow d="M650 430 H590" dashed />

      {/* Online request path, row 1. */}
      <DiagramNode
        x={40}
        y={64}
        width={200}
        height={76}
        label="ClinicalTrials.gov"
        detail={['public registry JSONL']}
      />
      <DiagramNode
        x={268}
        y={64}
        width={180}
        height={76}
        label="Ingest"
        detail={['streaming, normalized']}
      />
      <DiagramNode
        x={476}
        y={64}
        width={165}
        height={76}
        label="Document store"
        detail={['zstd-compressed']}
      />
      <DiagramNode
        x={669}
        y={64}
        width={251}
        height={76}
        label="NLP / eligibility parser"
        detail={['criteria to rules']}
      />

      {/* Online request path, row 2: index, serving and UI. */}
      <DiagramNode
        x={40}
        y={216}
        width={190}
        height={96}
        label="Index builder"
        detail={['segments + manifest', 'token positions']}
      />
      <DiagramNode
        x={280}
        y={216}
        width={330}
        height={96}
        label="Query server"
        detail={['BM25F', 'WAND/BMW', 'reranker + explanations']}
        tone="accent"
      />
      <DiagramNode
        x={670}
        y={216}
        width={190}
        height={96}
        label="Web UI"
        detail={['React + TypeScript']}
      />

      {/* Offline evaluation loop: deliberately outside the request path. */}
      <DiagramNode
        x={60}
        y={398}
        width={230}
        height={64}
        label="BEIR collections"
        detail={['nfcorpus, scifact, ...']}
        tone="muted"
      />
      <DiagramNode
        x={350}
        y={398}
        width={240}
        height={64}
        label="Evaluation harness"
        detail={['nDCG@10, MRR, recall']}
        tone="muted"
      />
      <DiagramNode
        x={650}
        y={398}
        width={250}
        height={64}
        label="Lucene baseline"
        detail={['Anserini BM25']}
        tone="muted"
      />

      <path d="M40 500 H920" className="arch-line arch-line--faint" />
      <g className="arch-titleblock">
        <rect x={700} y={502} width={220} height={34} />
        <text x={710} y={516} className="arch-detail">
          TRIALSCOPE · SYSTEM
        </text>
        <text x={710} y={528} className="arch-detail">
          SNAPSHOT 2026-12-06
        </text>
      </g>
    </svg>
  )
}

/** Stacked architecture drawing for phones and narrow columns. */
function NarrowArchitecture() {
  return (
    <svg
      className="architecture-diagram architecture--narrow"
      role="img"
      aria-label={COMPACT_LABEL}
      viewBox="0 0 360 566"
      xmlns="http://www.w3.org/2000/svg"
    >
      <desc>{COMPACT_LABEL}</desc>
      <defs>
        <marker
          id="arch-arrowhead-compact"
          viewBox="0 0 10 10"
          refX="9"
          refY="5"
          markerWidth="8"
          markerHeight="8"
          orient="auto-start-reverse"
        >
          <path d="M 0 1 L 9 5 L 0 9" className="arch-arrowhead" />
        </marker>
      </defs>

      {/* Connectors before the opaque node boxes. */}
      <path d="M26 44 V548" className="arch-line arch-line--faint" />
      {[46, 116, 186, 256, 326, 396, 466].map((y) => (
        <path key={`rail-${y}`} d={`M18 ${y} H34`} className="arch-line" />
      ))}
      {[74, 144, 214, 284, 354, 424].map((y) => (
        <Arrow
          key={`flow-${y}`}
          d={`M180 ${y} V${y + 8}`}
          markerId="arch-arrowhead-compact"
        />
      ))}

      <DiagramNode
        x={44}
        y={16}
        width={272}
        height={58}
        label="ClinicalTrials.gov"
        detail={['public registry JSONL']}
      />
      <DiagramNode
        x={44}
        y={86}
        width={272}
        height={58}
        label="Ingest"
        detail={['streaming, normalized']}
      />
      <DiagramNode
        x={44}
        y={156}
        width={272}
        height={58}
        label="Document store"
        detail={['zstd-compressed']}
      />
      <DiagramNode
        x={44}
        y={226}
        width={272}
        height={58}
        label="NLP / eligibility parser"
        detail={['criteria to rules']}
      />
      <DiagramNode
        x={44}
        y={296}
        width={272}
        height={58}
        label="Index builder"
        detail={['segments + manifest']}
      />
      <DiagramNode
        x={44}
        y={366}
        width={272}
        height={58}
        label="Query server"
        detail={['BM25F · WAND/BMW · reranker']}
        tone="accent"
      />
      <DiagramNode
        x={44}
        y={436}
        width={272}
        height={58}
        label="Web UI"
        detail={['React + TypeScript']}
      />

      <g className="arch-offline">
        <rect x={44} y={510} width={272} height={36} rx={0} />
        <text x={58} y={526} className="arch-group-label">
          OFFLINE EVALUATION
        </text>
        <text x={58} y={538} className="arch-detail">
          BEIR → HARNESS → LUCENE, NOT SERVING
        </text>
      </g>
    </svg>
  )
}

/** The two schematic variants; the page stylesheet shows one at a time. */
export function ArchitectureDiagram() {
  return (
    <figure className="architecture-figure" data-reveal="draw">
      <WideArchitecture />
      <NarrowArchitecture />
      <figcaption className="architecture-caption">
        Solid arrows are the request path; the dashed loop runs offline. The
        evaluation harness scores the same engine library against an
        Anserini/Lucene BM25 baseline on BEIR collections.
      </figcaption>
    </figure>
  )
}
