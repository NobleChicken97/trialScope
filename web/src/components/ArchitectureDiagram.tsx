/**
 * Architecture diagram for the About page (PRD section 7.8).
 *
 * Inline SVG: it scales with the page, inherits the site's CSS colors and
 * needs no extra dependency or network request. The online request path runs
 * left to right on the top row and continues on the second row; the offline
 * evaluation loop is drawn in its own dashed group so it is not mistaken for
 * serving code.
 *
 * Accessibility: the SVG is one image (`role="img"`) named by `aria-label`,
 * with a `<title>` as the fallback name, so screen readers get the pipeline
 * as a sentence instead of a stream of disconnected coordinates. Every box
 * also carries a visible text label.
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
  const lines = [label, ...detail]
  const lineHeight = 16
  const firstY =
    y + height / 2 - ((lines.length - 1) * lineHeight) / 2 + 4

  return (
    <g className={`arch-node arch-node--${tone}`}>
      <rect x={x} y={y} width={width} height={height} rx={8} />
      {lines.map((line, index) => (
        <text
          key={`${line}-${index}`}
          x={x + width / 2}
          y={firstY + index * lineHeight}
          textAnchor="middle"
          className={index === 0 ? 'arch-label' : 'arch-detail'}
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
}

function Arrow({ d, dashed = false }: ArrowProps) {
  return (
    <g className="arch-arrow">
      <path
        d={d}
        markerEnd="url(#arch-arrowhead)"
        className={dashed ? 'arch-line arch-line--dashed' : 'arch-line'}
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

export function ArchitectureDiagram() {
  return (
    <figure className="architecture-figure">
      <svg
        className="architecture-diagram"
        role="img"
        aria-label={DIAGRAM_LABEL}
        viewBox="0 0 960 500"
        xmlns="http://www.w3.org/2000/svg"
      >
        <title>TrialScope architecture</title>
        <defs>
          <marker
            id="arch-arrowhead"
            viewBox="0 0 10 10"
            refX="9"
            refY="5"
            markerWidth="7"
            markerHeight="7"
            orient="auto-start-reverse"
          >
            <path d="M 0 0 L 10 5 L 0 10 z" className="arch-arrowhead" />
          </marker>
        </defs>

        {/* Online request path, row 1: registry data to parsed rules. */}
        <DiagramNode
          x={40}
          y={56}
          width={200}
          height={72}
          label="ClinicalTrials.gov"
          detail={['public registry JSONL']}
        />
        <DiagramNode
          x={290}
          y={56}
          width={150}
          height={72}
          label="Ingest"
          detail={['streaming, normalized']}
        />
        <DiagramNode
          x={490}
          y={56}
          width={170}
          height={72}
          label="Document store"
          detail={['zstd-compressed']}
        />
        <DiagramNode
          x={710}
          y={56}
          width={210}
          height={72}
          label="NLP / eligibility parser"
          detail={['criteria to rules']}
        />

        <Arrow d="M240 92 H290" />
        <Arrow d="M440 92 H490" />
        <Arrow d="M660 92 H710" />
        {/* Parser output wraps around to the index builder on row 2. */}
        <Arrow d="M815 128 V164 H130 V196" />

        {/* Online request path, row 2: index, serving and UI. */}
        <DiagramNode
          x={40}
          y={196}
          width={190}
          height={92}
          label="Index builder"
          detail={['segments + manifest', 'token positions']}
        />
        <DiagramNode
          x={280}
          y={196}
          width={330}
          height={92}
          label="Query server"
          detail={['BM25F', 'WAND/BMW', 'reranker + explanations']}
          tone="accent"
        />
        <DiagramNode
          x={670}
          y={196}
          width={190}
          height={92}
          label="Web UI"
          detail={['React + TypeScript']}
        />

        <Arrow d="M230 242 H280" />
        <Arrow d="M610 242 H670" />

        {/* Offline evaluation loop: deliberately outside the request path. */}
        <g className="arch-offline">
          <rect x={40} y={330} width={880} height={150} rx={10} />
          <text x={56} y={354} className="arch-group-label">
            Offline evaluation loop (not on the request path)
          </text>
        </g>
        <DiagramNode
          x={60}
          y={380}
          width={230}
          height={68}
          label="BEIR collections"
          detail={['nfcorpus, scifact, ...']}
          tone="muted"
        />
        <DiagramNode
          x={350}
          y={380}
          width={240}
          height={68}
          label="Evaluation harness"
          detail={['nDCG@10, MRR, recall']}
          tone="muted"
        />
        <DiagramNode
          x={650}
          y={380}
          width={250}
          height={68}
          label="Lucene baseline"
          detail={['Anserini BM25']}
          tone="muted"
        />

        <Arrow d="M290 414 H350" dashed />
        <Arrow d="M650 414 H590" dashed />
      </svg>
      <figcaption className="architecture-caption">
        Solid arrows are the request path; the dashed loop runs offline. The
        evaluation harness scores the same engine library against an
        Anserini/Lucene BM25 baseline on BEIR collections.
      </figcaption>
    </figure>
  )
}
