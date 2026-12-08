/**
 * Parsing of the structured criterion explanations returned by
 * POST /api/v1/match.
 *
 * Each explanation carries `{line, text, kind}`. The server renders `line`
 * (crates/eligibility/src/explanation.rs) as:
 *
 *   `#<id> [<Kind>] <Result> (confidence <0.00>, profile field <field>): <reason>`
 *
 * The client splits that into displayable parts, keeps `text` and `kind` from
 * the structured object and groups the undecided criteria separately. Lines
 * that do not match the format are kept verbatim as the reason so nothing the
 * server sent is dropped.
 */

import type { MatchExplanation } from '../api'

/** One parsed criterion explanation. */
export interface CriterionLine {
  /** Criterion identifier within the trial's rule set, when present. */
  id: string
  /** Criterion kind, on-disk spelling from the server (`age`, ...). */
  kind: string
  /** Three-valued evaluation: `Satisfied`, `Violated` or `Unknown`. */
  result: string
  /** Parser confidence, as rendered by the server (`0.90`). */
  confidence: string
  /** Profile field used, or `none`. */
  profileField: string
  /** Why the criterion evaluated the way it did. */
  reason: string
  /** Original criterion text from the rule set. */
  text: string
  /** The rendered line exactly as the server sent it. */
  raw: string
}

const LINE_PATTERN =
  /^#(\d+) \[([^\]]+)\] (\w+) \(confidence ([\d.]+), profile field ([^)]+)\): (.*)$/

/** Parses one structured criterion explanation. */
export function parseCriterionLine(explanation: MatchExplanation): CriterionLine {
  const raw = explanation.line
  const parts = LINE_PATTERN.exec(raw)
  if (!parts) {
    return {
      id: '',
      kind: explanation.kind || 'other',
      result: 'Unknown',
      confidence: '',
      profileField: 'none',
      reason: raw,
      text: explanation.text,
      raw,
    }
  }
  return {
    id: parts[1],
    kind: explanation.kind || parts[2],
    result: parts[3],
    confidence: parts[4],
    profileField: parts[5],
    reason: parts[6],
    text: explanation.text,
    raw,
  }
}

/** Human-readable label of an on-disk criterion kind (`lab_value` -> `Lab value`). */
export function formatKind(kind: string): string {
  const words = kind.replace(/_/g, ' ').trim()
  if (words === '') return 'Other'
  return words.charAt(0).toUpperCase() + words.slice(1)
}

/** True when the criterion could not be decided from the profile. */
export function isUnknown(line: CriterionLine): boolean {
  return line.result === 'Unknown'
}
