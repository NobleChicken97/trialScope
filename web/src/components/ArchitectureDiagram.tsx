/**
 * Architecture diagram for the About page (PRD section 7.8).
 *
 * Inline SVG in the same technical-drawing language as the search-page
 * pipeline: hairline strokes, square nodes with no fills, mono metadata and a
 * single accent fill on the serving node. The online request path runs left to
 * right on the top row and continues on the second row; the offline evaluation
 * loop is a separate dashed group so it is not mistaken for serving code.
 *
 * Accessibility: the SVG is one image (`role="img"`) named by `aria-label`,
 * with a `<title>` as the fallback name and a `<desc>` that carries the full
 * pipeline sentence. Every box also has a visible text label.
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
        viewBox="0 0 960 540"
        xmlns="http://www.w3.org/2000/svg"
      >
        <title>TrialScope architecture</title>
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

        <path d="M40 42 H920" className="arch-line arch-line--faint" />

        {/* Online request path, row 1: registry data to parsed rules. */}
        <DiagramNode
          x={40}
          y={64}
          width={200}
          height={76}
          label="ClinicalTrials.gov"
          detail={['public registry JSONL']}
        />
        <DiagramNode
          x={290}
          y={64}
          width={150}
          height={76}
          label="Ingest"
          detail={['streaming, normalized']}
        />
        <DiagramNode
          x={490}
          y={64}
          width={170}
          height={76}
          label="Document store"
          detail={['zstd-compressed']}
        />
        <DiagramNode
          x={710}
          y={64}
          width={210}
          height={76}
          label="NLP / eligibility parser"
          detail={['criteria to rules']}
        />

        <Arrow d="M240 102 H290" />
        <Arrow d="M440 102 H490" />
        <Arrow d="M660 102 H710" />
        {/* Parser output wraps around to the index builder on row 2. */}
        <Arrow d="M815 140 V180 H130 V216" />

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

        <Arrow d="M230 264 H280" />
        <Arrow d="M610 264 H670" />

        {/* Offline evaluation loop: deliberately outside the request path. */}
        <g className="arch-offline">
          <rect x={40} y={352} width={880} height={134} rx={0} />
          <text x={56} y={376} className="arch-group-label">
            Offline evaluation loop (not on the request path)
          </text>
        </g>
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

        <Arrow d="M290 430 H350" dashed />
        <Arrow d="M650 430 H590" dashed />

        <path d="M40 508 H920" className="arch-line arch-line--faint" />
        <g className="arch-titleblock">
          <rect x={700} y={510} width={220} height={24} />
          <text x={710} y={520} className="arch-detail">
            TRIALSCOPE · SYSTEM
          </text>
          <text x={710} y={530} className="arch-detail">
            SNAPSHOT 2026-12-06
          </text>
        </g>
      </svg>
      <figcaption className="architecture-caption">
        Solid arrows are the request path; the dashed loop runs offline. The
        evaluation harness scores the same engine library against an
        Anserini/Lucene BM25 baseline on BEIR collections.
      </figcaption>
    </figure>
  )
}
