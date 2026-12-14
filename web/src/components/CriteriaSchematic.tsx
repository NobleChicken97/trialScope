/**
 * Criteria parse schematic for the trial sheet.
 *
 * It shows the path the sheet itself follows: registry prose, parsed
 * criteria, inclusion and exclusion polarity, then the numbered rows in the
 * list. Counts come from the record, so the drawing cannot claim a number the
 * list does not carry.
 *
 * The same technical-drawing grammar as the hero pipeline and the About
 * architecture: shared schematic tokens, opaque hairline boxes, uppercase mono
 * metadata, one accent marker. Two stacked/wide variants are swapped by CSS
 * so the compact drawing is not a shrunken wide one.
 *
 * Each stage is one `.criteria-stage` group so a pointer can lift it as a
 * whole. The groups are not focusable and carry no extra text: the drawing is
 * an enhancement, and the numbered list below is the accessible source.
 *
 * Paint order: arrows and decorative rules are drawn BEFORE the stage groups;
 * together with the opaque stage fill, that keeps connectors out of the box
 * interiors and stops them showing through a zoomed stage.
 *
 * Accessibility: each SVG is one image named by `aria-label` (no `<title>`
 * tooltip to cover the drawing on hover) with a `<desc>` carrying the counts.
 */
import type { EligibleCriterion } from '../api'

interface CriteriaSchematicProps {
  criteria: readonly EligibleCriterion[]
}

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
      <text x={x} y={y} className="schematic-kicker">
        {kicker}
      </text>
      <text x={x} y={y + 20} className="schematic-name">
        {name}
      </text>
    </>
  )
}

function Arrow({ x1, x2, y }: { x1: number; x2: number; y: number }) {
  return (
    <g className="schematic-line">
      <path
        d={`M${x1} ${y} H${x2 - 5}`}
        className="schematic-draw"
        pathLength={1}
      />
      <path
        d={`M${x2 - 10} ${y - 5} L${x2 - 5} ${y} L${x2 - 10} ${y + 5}`}
        className="schematic-draw"
        pathLength={1}
      />
    </g>
  )
}

/** Wide parse drawing for the desktop sheet. */
function WideCriteria({ criteria }: CriteriaSchematicProps) {
  const total = criteria.length
  const inclusion = criteria.filter((item) => item.polarity === 'inclusion').length
  const exclusion = total - inclusion

  return (
    <svg
      className="criteria-diagram criteria--wide"
      viewBox="-40 -10 1040 190"
      role="img"
      aria-label="Parsed eligibility criteria"
      xmlns="http://www.w3.org/2000/svg"
    >
      <desc>
        The registry eligibility text is parsed into {total} criteria: {inclusion}{' '}
        inclusion and {exclusion} exclusion. Each parsed span has one numbered
        row in the list below.
      </desc>

      {/* Connectors and the bottom rule are painted before the stages so the
          opaque stage boxes cover their ends. Four boxes share y=36 and
          height=86; the polarity box is 240 wide to fit two-digit counts. */}
      <Arrow x1={220} x2={250} y={79} />
      <Arrow x1={450} x2={480} y={79} />
      <Arrow x1={720} x2={750} y={79} />

      <path d="M20 136 H940" className="schematic-tick" fill="none" />
      <path d="M20 130 V142" className="schematic-tick" fill="none" />
      <path d="M940 130 V142" className="schematic-tick" fill="none" />

      <g className="criteria-stage">
        <g className="elig-node">
          <rect x={20} y={36} width={200} height={86} />
        </g>
        <StageLabel x={34} y={58} kicker="01 / SOURCE" name="Registry text" />
        <text x={34} y={98} className="schematic-note">
          AS REGISTERED
        </text>
      </g>

      <g className="criteria-stage">
        <g className="elig-node">
          <rect x={250} y={36} width={200} height={86} />
        </g>
        <StageLabel
          x={264}
          y={58}
          kicker="02 / PARSE"
          name={`${total} criteria`}
        />
        <text x={264} y={98} className="schematic-note">
          SPANS MARKED
        </text>
        <rect x={426} y={52} width={6} height={6} className="elig-marker" />
      </g>

      <g className="criteria-stage">
        <g className="elig-node">
          <rect x={480} y={36} width={240} height={86} />
        </g>
        <StageLabel x={494} y={58} kicker="03 / POLARITY" name="Two readings" />
        <text x={494} y={98} className="schematic-note">
          {inclusion} INCLUSION · {exclusion} EXCLUSION
        </text>
      </g>

      <g className="criteria-stage">
        <g className="elig-node">
          <rect x={750} y={36} width={190} height={86} />
        </g>
        <StageLabel x={764} y={58} kicker="04 / INDEX" name="Numbered rows" />
        <text x={764} y={98} className="schematic-note">
          ONE ROW PER CRITERION
        </text>
      </g>

      <text x={480} y={150} textAnchor="middle" className="schematic-note">
        EVERY PARSED SPAN HAS ONE NUMBERED ROW
      </text>
    </svg>
  )
}

/** Stacked parse drawing for phones and the modal's narrow width. */
function NarrowCriteria({ criteria }: CriteriaSchematicProps) {
  const total = criteria.length
  const inclusion = criteria.filter((item) => item.polarity === 'inclusion').length
  const exclusion = total - inclusion

  return (
    <svg
      className="criteria-diagram criteria--narrow"
      viewBox="-20 -10 400 370"
      role="img"
      aria-label="Parsed eligibility criteria, compact"
      xmlns="http://www.w3.org/2000/svg"
    >
      <desc>
        Four stacked stages: registry text, {total} criteria, {inclusion}{' '}
        inclusion and {exclusion} exclusion, and one numbered row per
        criterion.
      </desc>

      {/* Connectors and rules before the opaque stage boxes. The four boxes
          share x=44, width=296 and height=64, with 16-unit gaps so each
          transition arrow is visible in the gap. */}
      <path d="M26 40 V320" className="schematic-line" fill="none" />
      {[40, 120, 200, 280].map((y) => (
        <path
          key={`rail-${y}`}
          d={`M18 ${y} H34`}
          className="schematic-line"
          fill="none"
        />
      ))}
      {[
        [72, 88],
        [152, 168],
        [232, 248],
      ].map(([prevBottom, nextTop]) => {
        const start = prevBottom + 2
        const tip = nextTop - 2
        return (
          <g key={`flow-${prevBottom}`} className="schematic-line">
            <path
              d={`M192 ${start} V${tip}`}
              className="schematic-draw"
              pathLength={1}
            />
            <path
              d={`M187 ${tip - 5} L192 ${tip} L197 ${tip - 5}`}
              className="schematic-draw"
              pathLength={1}
            />
          </g>
        )
      })}
      <path d="M26 320 H336" className="schematic-tick" fill="none" />

      <g className="criteria-stage">
        <g className="elig-node">
          <rect x={44} y={8} width={296} height={64} />
        </g>
        <StageLabel x={58} y={26} kicker="01 / SOURCE" name="Registry text" />
        <text x={58} y={64} className="schematic-note">
          AS REGISTERED
        </text>
      </g>

      <g className="criteria-stage">
        <g className="elig-node">
          <rect x={44} y={88} width={296} height={64} />
        </g>
        <StageLabel
          x={58}
          y={106}
          kicker="02 / PARSE"
          name={`${total} criteria`}
        />
        <text x={58} y={144} className="schematic-note">
          SPANS MARKED
        </text>
      </g>

      <g className="criteria-stage">
        <g className="elig-node">
          <rect x={44} y={168} width={296} height={64} />
        </g>
        <StageLabel x={58} y={186} kicker="03 / POLARITY" name="Two readings" />
        <text x={58} y={224} className="schematic-note">
          {inclusion} INCLUSION · {exclusion} EXCLUSION
        </text>
      </g>

      <g className="criteria-stage">
        <g className="elig-node">
          <rect x={44} y={248} width={296} height={64} />
        </g>
        <StageLabel x={58} y={266} kicker="04 / INDEX" name="Numbered rows" />
        <text x={58} y={304} className="schematic-note">
          ONE ROW PER CRITERION
        </text>
      </g>

      <text x={48} y={340} className="schematic-note">
        ONE NUMBER PER PARSED SPAN
      </text>
    </svg>
  )
}

/** Figure wrapper with the shared drawing label. */
export function CriteriaSchematic({ criteria }: CriteriaSchematicProps) {
  return (
    <figure className="criteria-figure" data-reveal="draw">
      <p className="mono-label criteria-figure__label">
        FIG. 03 / CRITERIA PARSE
      </p>
      <WideCriteria criteria={criteria} />
      <NarrowCriteria criteria={criteria} />
    </figure>
  )
}
