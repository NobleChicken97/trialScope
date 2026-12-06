/**
 * Parsing of the rendered criterion lines returned by POST /api/v1/match.
 *
 * The server (crates/eligibility/src/explanation.rs) renders one line per
 * criterion as:
 *
 *   `#<id> [<Kind>] <Result> (confidence <0.00>, profile field <field>): <reason>`
 *
 * The client splits that into displayable parts and groups the undecided
 * criteria separately. Lines that do not match the format are kept verbatim
 * as the reason so nothing the server sent is dropped.
 */

/** One parsed criterion explanation line. */
export interface CriterionLine {
  /** Criterion identifier within the trial's rule set, when present. */
  id: string
  /** Criterion kind (`Age`, `Condition`, `LabValue`, ...). */
  kind: string
  /** Three-valued evaluation: `Satisfied`, `Violated` or `Unknown`. */
  result: string
  /** Parser confidence, as rendered by the server (`0.90`). */
  confidence: string
  /** Profile field used, or `none`. */
  profileField: string
  /** Why the criterion evaluated the way it did. */
  reason: string
  /** The line exactly as the server sent it. */
  raw: string
}

const LINE_PATTERN =
  /^#(\d+) \[([^\]]+)\] (\w+) \(confidence ([\d.]+), profile field ([^)]+)\): (.*)$/

/** Parses one rendered criterion line. */
export function parseCriterionLine(raw: string): CriterionLine {
  const parts = LINE_PATTERN.exec(raw)
  if (!parts) {
    return {
      id: '',
      kind: 'Other',
      result: 'Unknown',
      confidence: '',
      profileField: 'none',
      reason: raw,
      raw,
    }
  }
  return {
    id: parts[1],
    kind: parts[2],
    result: parts[3],
    confidence: parts[4],
    profileField: parts[5],
    reason: parts[6],
    raw,
  }
}

/** True when the criterion could not be decided from the profile. */
export function isUnknown(line: CriterionLine): boolean {
  return line.result === 'Unknown'
}
