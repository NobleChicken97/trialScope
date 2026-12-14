import { render, screen, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { HERO_STATS } from '../lib/heroCopy'
import { expectNoA11yViolations } from '../test/a11y'
import { mockApi } from '../test/helpers'
import { InfoPage } from './InfoPage'

/** Renders the page in a main landmark and waits for the stats request. */
async function renderInfo() {
  mockApi()
  const view = render(
    <main>
      <InfoPage />
    </main>,
  )
  // The panel fetches on mount; waiting keeps the test free of act warnings.
  expect(await screen.findByText('1,000')).toBeInTheDocument()
  return view
}

describe('InfoPage', () => {
  it('renders its own header and links to the reference pages', async () => {
    await renderInfo()

    expect(
      screen.getByRole('heading', { level: 1, name: 'Data and statistics' }),
    ).toBeInTheDocument()
    expect(screen.getByText('TRIALSCOPE / INFO')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'methodology' })).toHaveAttribute(
      'href',
      '/about',
    )
    expect(screen.getByRole('link', { name: 'glossary' })).toHaveAttribute(
      'href',
      '/glossary',
    )
  })

  it('draws the query pipeline under the FIG. 01 label', async () => {
    const { container } = await renderInfo()

    expect(screen.getByText('FIG. 01 / QUERY PATH')).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 2, name: 'Query pipeline' }),
    ).toBeInTheDocument()
    expect(container.querySelectorAll('.pipeline-diagram')).toHaveLength(2)
  })

  it('renders every measured stat from heroCopy in the band', async () => {
    const { container } = await renderInfo()

    const strip = container.querySelector('.stat-band .stat-strip')
    expect(strip).not.toBeNull()
    const band = within(strip as HTMLElement)
    for (const stat of HERO_STATS) {
      expect(band.getByText(stat.value)).toBeInTheDocument()
      expect(band.getByText(stat.label)).toBeInTheDocument()
    }
  })

  it('renders the live index, latency and demand panel', async () => {
    await renderInfo()

    const heading = screen.getByRole('heading', {
      level: 2,
      name: 'Index statistics',
    })
    const panel = heading.closest('section')
    expect(panel).not.toBeNull()
    expect(within(panel as HTMLElement).getByText('Trials indexed'))
      .toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 3, name: 'Request latency' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 3, name: 'Search demand' }),
    ).toBeInTheDocument()
  })

  it('passes axe in the page outline with the statistics loaded', async () => {
    const { container } = await renderInfo()

    await expectNoA11yViolations(container)
  })
})
