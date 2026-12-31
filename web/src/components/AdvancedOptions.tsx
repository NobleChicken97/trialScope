import { useEffect, useState } from 'react'
import type { GeoSearchValues } from '../lib/urlstate'
import { MAX_GEO_RADIUS_KM, parseGeoValues } from '../lib/urlstate'

/** Search switches shown by the advanced options disclosure. */
export interface AdvancedOptionsValues {
  /** Rescore the top candidates with the reranker. */
  rerank: boolean
  /** Expand query concepts before retrieval. */
  expand: boolean
  /** Proximity point for distance-aware search; absent means no geo search. */
  geo?: GeoSearchValues
}
interface AdvancedOptionsProps {
  /** Current switch values. */
  values: AdvancedOptionsValues
  /** Called with the full next selection when one control changes. */
  onChange: (next: AdvancedOptionsValues) => void
}

/** True when two geo points carry the same coordinates and radius. */
function sameGeo(
  left: GeoSearchValues | undefined,
  right: GeoSearchValues | undefined,
): boolean {
  return (
    left?.lat === right?.lat &&
    left?.lon === right?.lon &&
    left?.radiusKm === right?.radiusKm
  )
}

/**
 * Collapsible search options: the reranker and concept-expansion toggles,
 * plus the Nearby proximity point.
 *
 * Result order is not here: the sort control sits inline in the results
 * header, where the order it changes is visible. Closed by default so the
 * common search stays simple.
 *
 * The nearby fields are drafts: typing does not search on every keystroke
 * (a half-typed coordinate pair is not a valid search), so the point is
 * applied — and searched — only when "Apply nearby" is pressed. Clearing
 * all three fields and applying removes the point again.
 */
export function AdvancedOptions({ values, onChange }: AdvancedOptionsProps) {
  const [latText, setLatText] = useState(() =>
    values.geo === undefined ? '' : String(values.geo.lat),
  )
  const [lonText, setLonText] = useState(() =>
    values.geo === undefined ? '' : String(values.geo.lon),
  )
  const [radiusText, setRadiusText] = useState(() =>
    values.geo === undefined || values.geo.radiusKm === undefined
      ? ''
      : String(values.geo.radiusKm),
  )
  // A point restored from a link, a saved search or the chip replaces the
  // drafts; in-progress typing is untouched because the applied point only
  // changes when a search runs.
  useEffect(() => {
    setLatText(values.geo === undefined ? '' : String(values.geo.lat))
    setLonText(values.geo === undefined ? '' : String(values.geo.lon))
    setRadiusText(
      values.geo === undefined || values.geo.radiusKm === undefined
        ? ''
        : String(values.geo.radiusKm),
    )
  }, [values.geo])

  const allEmpty =
    latText.trim() === '' && lonText.trim() === '' && radiusText.trim() === ''
  const parsed = parseGeoValues(latText, lonText, radiusText)
  const applyDisabled = allEmpty
    ? values.geo === undefined
    : parsed === undefined || sameGeo(parsed, values.geo)

  return (
    <details className="advanced-options">
      <summary>Advanced options</summary>
      <div className="advanced-grid">
        <label className="toggle">
          <input
            type="checkbox"
            checked={values.rerank}
            onChange={(event) =>
              onChange({ ...values, rerank: event.target.checked })
            }
          />
          Rerank results
        </label>
        <label className="toggle">
          <input
            type="checkbox"
            checked={values.expand}
            onChange={(event) =>
              onChange({ ...values, expand: event.target.checked })
            }
          />
          Expand query
        </label>
      </div>
      <fieldset className="nearby-options">
        <legend className="mono-label">Nearby</legend>
        <div className="nearby-grid">
          <div className="filter">
            <label htmlFor="nearby-latitude">Latitude</label>
            <input
              id="nearby-latitude"
              type="number"
              inputMode="decimal"
              step="any"
              min={-90}
              max={90}
              placeholder="e.g. 51.05"
              value={latText}
              onChange={(event) => setLatText(event.target.value)}
            />
          </div>
          <div className="filter">
            <label htmlFor="nearby-longitude">Longitude</label>
            <input
              id="nearby-longitude"
              type="number"
              inputMode="decimal"
              step="any"
              min={-180}
              max={180}
              placeholder="e.g. 3.71667"
              value={lonText}
              onChange={(event) => setLonText(event.target.value)}
            />
          </div>
          <div className="filter nearby-grid__radius">
            <label htmlFor="nearby-radius">Within km</label>
            <input
              id="nearby-radius"
              type="number"
              inputMode="decimal"
              step="any"
              min={0}
              max={MAX_GEO_RADIUS_KM}
              placeholder="No distance limit"
              value={radiusText}
              onChange={(event) => setRadiusText(event.target.value)}
            />
          </div>
        </div>
        <button
          type="button"
          className="export-button"
          disabled={applyDisabled}
          onClick={() =>
            onChange({ ...values, geo: allEmpty ? undefined : parsed })
          }
        >
          Apply nearby
        </button>
      </fieldset>
      <p className="hint">
        Rerank and expand change which trials are retrieved. Reranking needs a
        reranker model on the server. Nearby latitude and longitude are used
        together: the radius limits results to trials with a site within that
        distance of the point, and each result shows its distance to the
        nearest site with coordinates. You can also filter by place in the
        search text, e.g. <code>city:Ghent</code> or <code>state:…</code>.
      </p>
    </details>
  )
}
