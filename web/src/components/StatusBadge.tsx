import { formatStatus, statusKey } from '../lib/format'

interface StatusStyle {
  glyph: string
  tone: 'positive' | 'info' | 'warning' | 'danger' | 'neutral'
}

const STATUS_STYLES: Record<string, StatusStyle> = {
  ACTIVE_NOT_RECRUITING: { glyph: '◐', tone: 'info' },
  COMPLETED: { glyph: '✓', tone: 'info' },
  ENROLLING_BY_INVITATION: { glyph: '◆', tone: 'positive' },
  NOT_YET_RECRUITING: { glyph: '○', tone: 'warning' },
  RECRUITING: { glyph: '●', tone: 'positive' },
  SUSPENDED: { glyph: '‖', tone: 'warning' },
  TERMINATED: { glyph: '■', tone: 'danger' },
  UNKNOWN: { glyph: '?', tone: 'neutral' },
  WITHDRAWN: { glyph: '✕', tone: 'danger' },
}

/**
 * Status badge with a text label and a shape glyph, so the status does not
 * depend on color alone (PRD accessibility requirement).
 */
export function StatusBadge({ status }: { status?: string | null }) {
  const key = statusKey(status)
  const style = STATUS_STYLES[key] ?? { glyph: '•', tone: 'neutral' }
  return (
    <span className={`status-badge status-badge--${style.tone}`} data-status={key}>
      <span className="status-glyph" aria-hidden="true">
        {style.glyph}
      </span>
      {formatStatus(status)}
    </span>
  )
}
