/**
 * Eligibility flow schematic for the Match page.
 *
 * The drawing is the argument of the page in one figure: a profile supplies
 * facts, parsed criteria are checked one by one, each check is satisfied,
 * violated or unknown, and the trial is grouped into one of three verdicts.
 * Unknown is drawn as a first-class branch because the product never treats
 * missing information as an exclusion.
 *
 * Two variants are in the DOM, one shown by CSS (the page stylesheet owns the
 * breakpoint). `--wide` is drawn at 600 units, the width of the verdict
 * column at desktop, so it renders near 1:1 rather than being shrunk; the
 * compact drawing is stacked rather than scaled, so labels stay legible at
 * 360px. Both are single accessible images named by `aria-label` (not a
 * `<title>`, which browsers render as a hover tooltip over the drawing) with
 * a `<desc>` that carries the explanation. Status is always stated in words
 * and a glyph, never by colour alone.
 *
 * Paint order: connectors and rules are drawn BEFORE the stage groups, and
 * every stage box has an opaque surface fill, so a connector can never show
 * through a box (including while a stage is zoomed on the trial sheet).
 */

/** A stage kicker plus its display-face name. */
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

/** Full-width column drawing, sized to the desktop verdict column. */
function WideFlow() {
  return (
    <svg
      className="eligibility-diagram eligibility--wide"
      viewBox="0 0 600 300"
      role="img"
      aria-label="TrialScope eligibility matching flow"
      xmlns="http://www.w3.org/2000/svg"
    >
      <desc>
        A profile supplies age, sex, conditions, medications and lab values.
        Parsed inclusion and exclusion criteria check each fact as satisfied,
        violated or unknown. Unknown criteria stay open, and trials are grouped
        as likely eligible, possibly eligible or likely ineligible.
      </desc>

      {/* Connectors are painted before the boxes so opaque stage fills cover
          their ends. Four columns share y=44 and height=148; the verdict
          column is wider (146) so its longest label keeps 10 units of air. */}
      <g className="schematic-line">
        <path d="M140 118 H148" className="schematic-draw" pathLength={1} />
        <path
          d="M143 113 L148 118 L143 123"
          className="schematic-draw"
          pathLength={1}
        />
        <path d="M284 118 H293" className="schematic-draw" pathLength={1} />
        <path
          d="M288 113 L293 118 L288 123"
          className="schematic-draw"
          pathLength={1}
        />
        <path d="M429 118 H438" className="schematic-draw" pathLength={1} />
        <path
          d="M433 113 L438 118 L433 123"
          className="schematic-draw"
          pathLength={1}
        />
      </g>

      {/* Dimension line under the whole path. */}
      <path d="M10 240 H590" className="schematic-tick" fill="none" />
      <path d="M10 234 V246" className="schematic-tick" fill="none" />
      <path d="M590 234 V246" className="schematic-tick" fill="none" />

      {/* 01 Profile. */}
      <g className="elig-stage">
        <g className="elig-node">
          <rect x={10} y={44} width={130} height={148} />
        </g>
        <StageLabel x={22} y={64} kicker="01 / PROFILE" name="Profile" />
        <text x={22} y={130} className="schematic-note">
          AGE · SEX
        </text>
        <text x={22} y={153} className="schematic-note">
          CONDITIONS
        </text>
        <text x={22} y={176} className="schematic-note">
          MEDS · LABS
        </text>
      </g>

      {/* 02 Criteria. */}
      <g className="elig-stage">
        <g className="elig-node">
          <rect x={154} y={44} width={130} height={148} />
        </g>
        <StageLabel x={166} y={64} kicker="02 / CRITERIA" name="Criteria" />
        <text x={166} y={130} className="schematic-note">
          INCLUSION +
        </text>
        <text x={166} y={153} className="schematic-note">
          EXCLUSION
        </text>
        <text x={166} y={176} className="schematic-note">
          ONE RULE EACH
        </text>
      </g>

      {/* 03 Three-valued check. The tallest column (three ruled rows) sets
          the shared y=44 / height=148 that all four boxes use. */}
      <g className="elig-stage">
        <g className="elig-node">
          <rect x={299} y={44} width={130} height={148} />
        </g>
        <StageLabel x={311} y={64} kicker="03 / CHECK" name="Check" />
        <g className="elig-row elig-row--satisfied">
          <rect
            x={311}
            y={98}
            width={16}
            height={16}
            className="schematic-glyph"
          />
          <text x={319} y={110} className="elig-glyph-text">
            ✓
          </text>
          <text
            x={333}
            y={106}
            className="schematic-note schematic-note--strong"
          >
            SATISFIED
          </text>
          <text x={333} y={118} className="schematic-note">
            MEETS IT
          </text>
        </g>
        <g className="elig-row elig-row--violated">
          <rect
            x={311}
            y={130}
            width={16}
            height={16}
            className="schematic-glyph"
          />
          <text x={319} y={142} className="elig-glyph-text">
            ×
          </text>
          <text
            x={333}
            y={138}
            className="schematic-note schematic-note--strong"
          >
            VIOLATED
          </text>
          <text x={333} y={150} className="schematic-note">
            CONFLICTS
          </text>
        </g>
        <g className="elig-row elig-row--unknown">
          <rect
            x={311}
            y={162}
            width={16}
            height={16}
            className="schematic-glyph"
          />
          <text x={319} y={174} className="elig-glyph-text">
            ?
          </text>
          <text
            x={333}
            y={170}
            className="schematic-note schematic-note--strong"
          >
            UNKNOWN
          </text>
          <text x={333} y={182} className="schematic-note">
            SILENT
          </text>
        </g>
      </g>

      {/* 04 Verdict. Wider than the other columns so "POSSIBLY ELIGIBLE"
          keeps its padding inside the right edge of the 600-unit canvas. */}
      <g className="elig-stage">
        <g className="elig-node elig-node--accent">
          <rect x={444} y={44} width={146} height={148} />
        </g>
        <StageLabel x={456} y={64} kicker="04 / VERDICT" name="Verdict" />
        <text
          x={456}
          y={130}
          className="schematic-note schematic-note--strong"
        >
          LIKELY ELIGIBLE
        </text>
        <text x={456} y={153} className="schematic-note">
          POSSIBLY ELIGIBLE
        </text>
        <text x={456} y={176} className="schematic-note">
          LIKELY INELIGIBLE
        </text>
        <rect x={572} y={56} width={6} height={6} className="elig-marker" />
      </g>

      <text x={300} y={262} textAnchor="middle" className="schematic-note">
        UNKNOWN NEVER EXCLUDES A TRIAL
      </text>
    </svg>
  )
}

/** Stacked flow for phones and the narrow verdict column. */
function NarrowFlow() {
  return (
    <svg
      className="eligibility-diagram eligibility--narrow"
      viewBox="0 0 360 540"
      role="img"
      aria-label="TrialScope eligibility matching flow, compact"
      xmlns="http://www.w3.org/2000/svg"
    >
      <desc>
        Four stacked stages: profile facts, parsed criteria, a satisfied,
        violated or unknown check, and the grouped verdict. Unknown criteria
        stay open.
      </desc>

      {/* Connectors before stage groups. */}
      <path d="M26 48 V502" className="schematic-line" fill="none" />
      {[56, 148, 240, 332, 424].map((y) => (
        <path
          key={`rail-${y}`}
          d={`M18 ${y} H34`}
          className="schematic-line"
          fill="none"
        />
      ))}
      {[96, 188, 370].map((y) => (
        <g key={`flow-${y}`} className="schematic-line">
          <path
            d={`M192 ${y} V${y + 12}`}
            className="schematic-draw"
            pathLength={1}
          />
          <path
            d={`M187 ${y + 7} L192 ${y + 12} L197 ${y + 7}`}
            className="schematic-draw"
            pathLength={1}
          />
        </g>
      ))}
      <path d="M26 502 H336" className="schematic-tick" fill="none" />

      {/* 01 Profile. */}
      <g className="elig-stage">
        <g className="elig-node">
          <rect x={44} y={20} width={296} height={72} />
        </g>
        <StageLabel x={58} y={40} kicker="01 / PROFILE" name="Profile" />
        <text x={58} y={78} className="schematic-note">
          AGE · SEX · CONDITIONS · LABS
        </text>
      </g>

      {/* 02 Criteria. */}
      <g className="elig-stage">
        <g className="elig-node">
          <rect x={44} y={112} width={296} height={72} />
        </g>
        <StageLabel
          x={58}
          y={132}
          kicker="02 / CRITERIA"
          name="Parsed criteria"
        />
        <text x={58} y={170} className="schematic-note">
          INCLUSION + EXCLUSION
        </text>
      </g>

      {/* 03 Three-valued check, one ruled stage per result. */}
      <g className="elig-row elig-row--satisfied elig-stage">
        <rect x={44} y={204} width={296} height={48} className="elig-node" />
        <rect
          x={58}
          y={218}
          width={20}
          height={20}
          className="schematic-glyph"
        />
        <text x={68} y={233} className="elig-glyph-text">
          ✓
        </text>
        <text x={88} y={226} className="schematic-note schematic-note--strong">
          SATISFIED
        </text>
        <text x={88} y={240} className="schematic-note">
          PROFILE MEETS IT
        </text>
      </g>
      <g className="elig-row elig-row--violated elig-stage">
        <rect x={44} y={260} width={296} height={48} className="elig-node" />
        <rect
          x={58}
          y={274}
          width={20}
          height={20}
          className="schematic-glyph"
        />
        <text x={68} y={289} className="elig-glyph-text">
          ×
        </text>
        <text x={88} y={282} className="schematic-note schematic-note--strong">
          VIOLATED
        </text>
        <text x={88} y={296} className="schematic-note">
          PROFILE CONFLICTS
        </text>
      </g>
      <g className="elig-row elig-row--unknown elig-stage">
        <rect x={44} y={316} width={296} height={48} className="elig-node" />
        <rect
          x={58}
          y={330}
          width={20}
          height={20}
          className="schematic-glyph"
        />
        <text x={68} y={345} className="elig-glyph-text">
          ?
        </text>
        <text x={88} y={338} className="schematic-note schematic-note--strong">
          UNKNOWN
        </text>
        <text x={88} y={352} className="schematic-note">
          PROFILE IS SILENT
        </text>
      </g>

      {/* 04 Verdict. */}
      <g className="elig-stage">
        <g className="elig-node elig-node--accent">
          <rect x={44} y={388} width={296} height={100} />
        </g>
        <StageLabel x={58} y={408} kicker="04 / VERDICT" name="Grouped result" />
        <text
          x={58}
          y={448}
          className="schematic-note schematic-note--strong"
        >
          LIKELY ELIGIBLE
        </text>
        <text x={58} y={464} className="schematic-note">
          POSSIBLY ELIGIBLE
        </text>
        <text x={58} y={480} className="schematic-note">
          LIKELY INELIGIBLE
        </text>
        <rect x={322} y={396} width={6} height={6} className="elig-marker" />
      </g>

      <text x={48} y={522} className="schematic-note">
        UNKNOWN NEVER EXCLUDES
      </text>
    </svg>
  )
}

/** Figure wrapper with the drawing label used across the schematics. */
export function EligibilityFlow() {
  return (
    <figure className="eligibility-figure" data-reveal="draw">
      <p className="mono-label eligibility-figure__label">
        FIG. 02 / ELIGIBILITY FLOW
      </p>
      <WideFlow />
      <NarrowFlow />
    </figure>
  )
}
