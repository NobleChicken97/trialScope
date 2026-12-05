/**
 * The safety statement. It is required on every page (PRD section 14,
 * docs/safety.md) and mirrors the `safety` field of every API response.
 */
export function SafetyBanner() {
  return (
    <aside className="safety-banner" role="note" aria-label="Safety notice">
      <span className="safety-icon" aria-hidden="true">
        !
      </span>
      <p>
        <strong>Informational and educational project.</strong> Not a medical
        device and not medical advice.
      </p>
    </aside>
  )
}
