import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { expectNoA11yViolations } from '../test/a11y'
import { AboutPage } from './AboutPage'

describe('AboutPage', () => {
  it('renders the independence statement', () => {
    render(<AboutPage />)

    expect(
      screen.getByText(/not affiliated with any company or sponsor/i),
    ).toBeInTheDocument()
  })

  it('states the safety disclaimer and attributes the data', () => {
    render(<AboutPage />)

    expect(
      screen.getByText(/not a medical device and not medical advice/i),
    ).toBeInTheDocument()
    const registryLinks = screen.getAllByRole('link', {
      name: 'ClinicalTrials.gov',
    })
    expect(registryLinks.length).toBeGreaterThan(0)
    for (const link of registryLinks) {
      expect(link).toHaveAttribute('href', 'https://clinicaltrials.gov/')
    }
    expect(
      screen.getByText(/U\.S\. National Library of Medicine/),
    ).toBeInTheDocument()
  })

  it('passes axe', async () => {
    const { container } = render(
      <main>
        <AboutPage />
      </main>,
    )

    await expectNoA11yViolations(container)
  })

  it('summarizes the limitations', () => {
    render(<AboutPage />)

    expect(screen.getByRole('heading', { name: 'Limitations' })).toBeInTheDocument()
    expect(screen.getByText(/never dropped/i)).toBeInTheDocument()
  })
})
