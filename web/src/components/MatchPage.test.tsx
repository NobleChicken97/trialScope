import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { MatchPage } from './MatchPage'
import { expectNoA11yViolations } from '../test/a11y'
import { MATCH_WORDING, SAFETY, jsonResponse, matchResponse, mockApi } from '../test/helpers'

/** Fills the minimum profile needed for a valid submit. */
async function fillMinimalProfile(user: ReturnType<typeof userEvent.setup>) {
  await user.type(screen.getByLabelText('Age (years)'), '45')
  await user.selectOptions(screen.getByLabelText('Sex'), 'female')
  await user.type(screen.getByLabelText('Conditions'), 'breast cancer')
}

describe('MatchPage', () => {
  it('shows the content warning before any profile field', () => {
    render(<MatchPage />)

    const warning = screen.getByRole('note', {
      name: 'Before you enter a profile',
    })
    expect(warning).toHaveTextContent(
      'Not medical advice. Do not enter names or identifying information. Profiles are processed in memory and never stored.',
    )
  })

  it('fills the sample profile and runs a match from the empty state', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.click(
      screen.getByRole('button', { name: 'Use a sample profile' }),
    )

    expect(screen.getByLabelText('Age (years)')).toHaveValue(45)
    expect(screen.getByLabelText('Sex')).toHaveValue('female')
    // The chip remove button also carries a condition-derived label, so
    // narrow this to the text input the label points at.
    expect(
      screen.getByLabelText('Conditions', { selector: 'input' }),
    ).toHaveValue('breast cancer')

    expect(
      await screen.findByRole('heading', { name: /likely eligible \(1\)/i }),
    ).toBeInTheDocument()
    // The shortcut lives in the empty state, so it is gone once results show.
    expect(
      screen.queryByRole('button', { name: 'Use a sample profile' }),
    ).not.toBeInTheDocument()

    const call = fetchMock.mock.calls.find(([input]) =>
      String(input).includes('/api/v1/match'),
    )
    expect(call).toBeTruthy()
    expect(JSON.parse(String(call?.[1]?.body))).toMatchObject({
      age_years: 45,
      sex: 'female',
      conditions: ['breast cancer'],
    })
  })

  it('shows upfront that one of condition, medication or note is required', () => {
    render(<MatchPage />)

    expect(
      screen.getByText(
        'All profile fields are optional except one of: a condition, a medication, or a note.',
      ),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        /Optional\. Age, sex, performance status and pregnancy can be left blank\./,
      ),
    ).toBeInTheDocument()
  })

  it('scrolls to and focuses the results status after a match on a narrow viewport', async () => {
    mockApi()
    vi.stubGlobal(
      'matchMedia',
      (query: string) => ({
        matches: query === '(max-width: 1023px)',
        media: query,
        onchange: null,
        addListener() {},
        removeListener() {},
        addEventListener() {},
        removeEventListener() {},
        dispatchEvent: () => false,
      }),
    )
    // jsdom has no scrollIntoView at all (production code calls it
    // optionally), so define a stub the test can assert on and remove.
    const scrollIntoView = vi.fn()
    Object.defineProperty(Element.prototype, 'scrollIntoView', {
      configurable: true,
      writable: true,
      value: scrollIntoView,
    })
    const user = userEvent.setup()
    render(<MatchPage />)

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    const status = await screen.findByText(/Showing 3 matched trials/)
    await waitFor(() => expect(status).toHaveFocus())
    expect(scrollIntoView).toHaveBeenCalledWith(
      expect.objectContaining({ block: 'start' }),
    )
    delete (Element.prototype as unknown as Record<string, unknown>)
      .scrollIntoView
  })

  it('passes axe on the initial form', async () => {
    const { container } = render(
      <main>
        <MatchPage />
      </main>,
    )

    await expectNoA11yViolations(container)
  })

  it('passes axe on the API error state', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => jsonResponse({ error: 'The profile is too large' }, 413)),
    )
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <MatchPage />
      </main>,
    )

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'The profile is too large',
    )
    await expectNoA11yViolations(container)
  })

  it('passes axe on the empty-results state', async () => {
    mockApi({
      match: {
        ...matchResponse,
        likely_eligible: [],
        possibly_eligible: [],
        likely_ineligible: [],
      },
    })
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <MatchPage />
      </main>,
    )

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(await screen.findByText(/Showing 0 matched trials/)).toBeInTheDocument()
    // Scoped to the screen results: the (hidden) print summary repeats the
    // empty-group line for the paper copy.
    const results = screen.getByRole('region', { name: 'Match results' })
    expect(within(results).getAllByText('No trials in this group.')).toHaveLength(3)
    await expectNoA11yViolations(container)
  })

  it('submits the profile to POST /api/v1/match with the right body', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.type(screen.getByLabelText('Age (years)'), '45')
    await user.selectOptions(screen.getByLabelText('Sex'), 'female')
    await user.type(
      screen.getByLabelText('Conditions'),
      'breast cancer, diabetes',
    )
    await user.type(screen.getByLabelText('Medications'), 'metformin')

    await user.click(screen.getByRole('button', { name: 'Add lab value' }))
    await user.type(screen.getByLabelText('Lab name 1'), 'creatinine')
    await user.type(screen.getByLabelText('Value 1'), '1')
    await user.type(screen.getByLabelText('Unit 1'), 'mg/dL')

    await user.selectOptions(
      screen.getByLabelText('Performance status (ECOG)'),
      '1',
    )
    await user.selectOptions(screen.getByLabelText('Pregnant'), 'no')
    await user.type(
      screen.getByLabelText('Free-text notes'),
      'Looking for trials near home',
    )

    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(
      await screen.findByRole('heading', { name: /likely eligible \(1\)/i }),
    ).toBeInTheDocument()

    const call = fetchMock.mock.calls.find(([input]) =>
      String(input).includes('/api/v1/match'),
    )
    expect(call).toBeTruthy()
    const init = call?.[1]
    expect(init?.method).toBe('POST')
    expect(init?.headers).toMatchObject({
      'Content-Type': 'application/json',
    })
    expect(JSON.parse(String(init?.body))).toEqual({
      k: 20,
      age_years: 45,
      sex: 'female',
      conditions: ['breast cancer', 'diabetes'],
      medications: ['metformin'],
      labs: [{ name: 'creatinine', value: 1, unit: 'mg/dL' }],
      performance_status: 1,
      pregnant: false,
      notes: 'Looking for trials near home',
    })
  })

  it('renders the three verdict groups with counts and the server wording', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(
      await screen.findByRole('heading', { name: /likely eligible \(1\)/i }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { name: /possibly eligible \(1\)/i }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { name: /likely ineligible \(1\)/i }),
    ).toBeInTheDocument()

    // The server wording is repeated in every group, plus once in the
    // print-only summary header (screen-hidden but present in the DOM).
    expect(screen.getAllByText(MATCH_WORDING)).toHaveLength(4)
  })

  it('shows the print summary and print button only after a match', async () => {
    mockApi()
    const print = vi.fn()
    vi.stubGlobal('print', print)
    const user = userEvent.setup()
    render(<MatchPage />)

    expect(
      screen.queryByRole('heading', { name: 'TrialScope eligibility summary' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: 'Print eligibility summary' }),
    ).not.toBeInTheDocument()

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(
      await screen.findByRole('heading', {
        name: 'TrialScope eligibility summary',
      }),
    ).toBeInTheDocument()

    await user.click(
      screen.getByRole('button', { name: 'Print eligibility summary' }),
    )
    expect(print).toHaveBeenCalledTimes(1)
    vi.unstubAllGlobals()
  })

  it('expands a result into criterion lines with unknown criteria in their own group', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    const card = await screen.findByRole('article', {
      name: /example therapy for breast cancer/i,
    })
    const toggle = within(card).getByRole('button', { name: 'Show criteria' })
    expect(toggle).toHaveAttribute('aria-expanded', 'false')

    await user.click(toggle)

    expect(toggle).toHaveAttribute('aria-expanded', 'true')
    expect(within(card).getByText('Age')).toBeInTheDocument()
    const evaluated = within(card).getByRole('list', {
      name: 'Evaluated criteria',
    })
    expect(within(evaluated).getByText('Satisfied')).toBeInTheDocument()
    expect(within(card).getByText('confidence 0.90')).toBeInTheDocument()
    expect(
      within(card).getByText(/age 45 is within 18-75/),
    ).toBeInTheDocument()

    const unknown = within(card).getByRole('region', {
      name: /unknown criteria/i,
    })
    expect(
      within(unknown).getByRole('heading', { name: 'Unknown criteria (1)' }),
    ).toBeInTheDocument()
    expect(within(unknown).getByText('Condition')).toBeInTheDocument()

    await user.click(within(card).getByRole('button', { name: 'Hide criteria' }))
    expect(within(card).queryByText('Age')).not.toBeInTheDocument()
  })

  it('passes axe with a result card expanded', async () => {
    mockApi()
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <MatchPage />
      </main>,
    )

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    const card = await screen.findByRole('article', {
      name: /example therapy for breast cancer/i,
    })
    await user.click(within(card).getByRole('button', { name: 'Show criteria' }))
    expect(within(card).getByRole('button', { name: 'Hide criteria' })).toHaveAttribute(
      'aria-expanded',
      'true',
    )

    await expectNoA11yViolations(container)
  })

  it('adds and removes lab rows', async () => {
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.click(screen.getByRole('button', { name: 'Add lab value' }))
    await user.click(screen.getByRole('button', { name: 'Add lab value' }))
    expect(screen.getByLabelText('Lab name 2')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Remove lab row 1' }))
    expect(screen.queryByLabelText('Lab name 2')).not.toBeInTheDocument()
    expect(screen.getByLabelText('Lab name 1')).toBeInTheDocument()
  })

  it('sends entered biomarkers in the match POST body', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    expect(
      screen.getByText(/Known biomarker test results, exactly as reported/),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/This does not confirm eligibility for any trial/),
    ).toBeInTheDocument()

    await fillMinimalProfile(user)
    await user.type(
      screen.getByLabelText('Biomarkers', { selector: 'input' }),
      'EGFR T790M, HER2-positive',
    )
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(
      await screen.findByRole('heading', { name: /likely eligible \(1\)/i }),
    ).toBeInTheDocument()

    const call = fetchMock.mock.calls.find(([input]) =>
      String(input).includes('/api/v1/match'),
    )
    expect(call).toBeTruthy()
    expect(JSON.parse(String(call?.[1]?.body))).toMatchObject({
      biomarkers: ['EGFR T790M', 'HER2-positive'],
    })
  })

  it('removes a biomarker entry with its chip', async () => {
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.type(
      screen.getByLabelText('Biomarkers', { selector: 'input' }),
      'EGFR T790M, HER2-positive',
    )
    await user.click(
      screen.getByRole('button', { name: 'Remove biomarker EGFR T790M' }),
    )

    expect(
      screen.getByLabelText('Biomarkers', { selector: 'input' }),
    ).toHaveValue('HER2-positive')
    expect(
      screen.queryByRole('button', { name: 'Remove biomarker EGFR T790M' }),
    ).not.toBeInTheDocument()
  })

  it('blocks submission on client-side validation errors', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.type(screen.getByLabelText('Age (years)'), '200')
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    const alert = screen.getByRole('alert')
    expect(alert).toHaveTextContent(
      'Age must be a whole number between 0 and 120.',
    )
    // A failed submit must move focus to the alert, not leave the reader
    // looking at an unchanged form.
    await waitFor(() => expect(alert).toHaveFocus())
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('rejects a male profile marked pregnant and sends no match request', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.selectOptions(screen.getByLabelText('Sex'), 'male')
    await user.selectOptions(screen.getByLabelText('Pregnant'), 'yes')
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(screen.getByRole('alert')).toHaveTextContent(
      'A profile cannot be both male and pregnant. Change sex or clear pregnancy.',
    )
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('submits a female profile marked pregnant', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.selectOptions(screen.getByLabelText('Sex'), 'female')
    await user.selectOptions(screen.getByLabelText('Pregnant'), 'yes')
    await user.type(screen.getByLabelText('Conditions'), 'breast cancer')
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    await screen.findByRole('heading', { name: /likely eligible \(1\)/i })
    const call = fetchMock.mock.calls.find(([input]) =>
      String(input).includes('/api/v1/match'),
    )
    expect(JSON.parse(String(call?.[1]?.body))).toMatchObject({
      sex: 'female',
      pregnant: true,
    })
  })

  it('submits pregnancy when sex is not provided', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.selectOptions(screen.getByLabelText('Pregnant'), 'yes')
    await user.type(screen.getByLabelText('Conditions'), 'breast cancer')
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    await screen.findByRole('heading', { name: /likely eligible \(1\)/i })
    const call = fetchMock.mock.calls.find(([input]) =>
      String(input).includes('/api/v1/match'),
    )
    const submitted = JSON.parse(String(call?.[1]?.body))
    expect(submitted).toMatchObject({ pregnant: true })
    expect(submitted).not.toHaveProperty('sex')
  })

  it('requires at least one free-text field', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(screen.getByRole('alert')).toHaveTextContent(
      'Enter at least one condition, medication, or note',
    )
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('rejects a structured-only profile without posting a match request', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.type(screen.getByLabelText('Age (years)'), '45')
    await user.selectOptions(screen.getByLabelText('Sex'), 'female')
    await user.click(screen.getByRole('button', { name: 'Add lab value' }))
    await user.type(screen.getByLabelText('Lab name 1'), 'creatinine')
    await user.type(screen.getByLabelText('Value 1'), '1')
    await user.type(screen.getByLabelText('Unit 1'), 'mg/dL')

    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(screen.getByRole('alert')).toHaveTextContent(
      'Enter at least one condition, medication, or note: a match needs text to find candidate trials.',
    )
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('shows the fields extracted from the notes, editable and removable', async () => {
    mockApi({
      extract: {
        extracted: [
          { field: 'age', value: '45', span: [0, 11], confidence: 0.9 },
          {
            field: 'condition',
            value: 'breast cancer',
            span: [17, 30],
            confidence: 0.5,
          },
        ],
        safety: SAFETY,
      },
    })
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.type(
      screen.getByLabelText('Free-text notes'),
      '45 year old with breast cancer',
    )
    await user.tab()

    expect(await screen.findByLabelText('Extracted Age')).toHaveValue(45)
    expect(screen.getByLabelText('Extracted Condition')).toHaveValue(
      'breast cancer',
    )
    // The source column slices the notes at the reported byte span.
    expect(screen.getByText('45 year old')).toBeInTheDocument()
    expect(screen.getByText('breast cancer', { selector: 'code' })).toBeInTheDocument()

    await user.click(
      screen.getByRole('button', { name: 'Remove extracted Condition' }),
    )
    expect(screen.queryByLabelText('Extracted Condition')).not.toBeInTheDocument()
  })

  it('editing an extracted field changes the submitted body', async () => {
    const fetchMock = mockApi({
      extract: {
        extracted: [{ field: 'age', value: '45', span: [0, 11], confidence: 0.9 }],
        safety: SAFETY,
      },
    })
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.type(screen.getByLabelText('Free-text notes'), '45 year old')
    await user.tab()
    const age = await screen.findByLabelText('Extracted Age')
    await user.clear(age)
    await user.type(age, '50')

    await user.click(screen.getByRole('button', { name: 'Match trials' }))
    await screen.findByRole('heading', { name: /likely eligible \(1\)/i })

    const call = fetchMock.mock.calls.find(([input]) =>
      String(input).includes('/api/v1/match'),
    )
    expect(JSON.parse(String(call?.[1]?.body))).toMatchObject({
      age_years: 50,
      notes: '45 year old',
    })
  })

  it('removing an extracted field drops it from the submitted body', async () => {
    const fetchMock = mockApi({
      extract: {
        extracted: [
          {
            field: 'condition',
            value: 'breast cancer',
            span: [0, 13],
            confidence: 0.5,
          },
        ],
        safety: SAFETY,
      },
    })
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.type(screen.getByLabelText('Free-text notes'), 'breast cancer')
    await user.tab()
    await user.click(
      await screen.findByRole('button', { name: 'Remove extracted Condition' }),
    )

    await user.click(screen.getByRole('button', { name: 'Match trials' }))
    await screen.findByRole('heading', { name: /likely eligible \(1\)/i })

    const call = fetchMock.mock.calls.find(([input]) =>
      String(input).includes('/api/v1/match'),
    )
    const body = JSON.parse(String(call?.[1]?.body))
    expect(body).not.toHaveProperty('conditions')
    expect(body.notes).toBe('breast cancer')
  })

  it('keeps explicit form values over extracted ones', async () => {
    const fetchMock = mockApi({
      extract: {
        extracted: [{ field: 'age', value: '45', span: [0, 11], confidence: 0.9 }],
        safety: SAFETY,
      },
    })
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.type(screen.getByLabelText('Age (years)'), '30')
    await user.type(screen.getByLabelText('Free-text notes'), '45 year old')
    await user.tab()
    await screen.findByLabelText('Extracted Age')

    await user.click(screen.getByRole('button', { name: 'Match trials' }))
    await screen.findByRole('heading', { name: /likely eligible \(1\)/i })

    const call = fetchMock.mock.calls.find(([input]) =>
      String(input).includes('/api/v1/match'),
    )
    expect(JSON.parse(String(call?.[1]?.body))).toMatchObject({ age_years: 30 })
  })

  it('passes axe with the extracted-fields panel', async () => {
    mockApi({
      extract: {
        extracted: [
          { field: 'age', value: '45', span: [0, 11], confidence: 0.9 },
          { field: 'pregnant', value: 'true', span: [12, 20], confidence: 0.8 },
        ],
        safety: SAFETY,
      },
    })
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <MatchPage />
      </main>,
    )

    await user.type(
      screen.getByLabelText('Free-text notes'),
      '45 year old pregnant',
    )
    await user.tab()
    await screen.findByLabelText('Extracted Age')

    await expectNoA11yViolations(container)
  })

  it('restores biomarkers from the URL fragment', () => {
    window.location.hash =
      '#/match?p=' +
      encodeURIComponent(JSON.stringify({ b: ['EGFR T790M', 'HER2-positive'] }))
    render(<MatchPage />)

    expect(
      screen.getByLabelText('Biomarkers', { selector: 'input' }),
    ).toHaveValue('EGFR T790M, HER2-positive')
    expect(
      screen.getByRole('button', { name: 'Remove biomarker EGFR T790M' }),
    ).toBeInTheDocument()
  })

  it('restores the profile from the URL', async () => {
    window.location.hash =
      '#/match?p=' +
      encodeURIComponent(
        JSON.stringify({
          a: 45,
          s: 'female',
          c: ['breast cancer', 'diabetes'],
          m: ['metformin'],
          l: [{ n: 'creatinine', v: 1.2, u: 'mg/dL' }],
          ps: 1,
          pr: false,
          n: 'restored notes',
        }),
      )
    render(<MatchPage />)

    expect(screen.getByLabelText('Age (years)')).toHaveValue(45)
    expect(screen.getByLabelText('Sex')).toHaveValue('female')
    expect(screen.getByLabelText('Conditions')).toHaveValue(
      'breast cancer, diabetes',
    )
    expect(screen.getByLabelText('Medications')).toHaveValue('metformin')
    expect(screen.getByLabelText('Lab name 1')).toHaveValue('creatinine')
    expect(screen.getByLabelText('Performance status (ECOG)')).toHaveValue('1')
    expect(screen.getByLabelText('Pregnant')).toHaveValue('no')
    expect(screen.getByLabelText('Free-text notes')).toHaveValue(
      'restored notes',
    )
    expect(screen.getByLabelText('Include notes in link')).toBeChecked()
  })

  it('keeps updating the URL after restoring conditions that split on comma', async () => {
    const user = userEvent.setup()
    window.history.replaceState(
      null,
      '',
      '/match#p=' + encodeURIComponent(JSON.stringify({ c: ['diabetes, type 2'] })),
    )
    render(<MatchPage />)

    expect(screen.getByLabelText('Conditions')).toHaveValue('diabetes, type 2')

    await user.type(screen.getByLabelText('Age (years)'), '45')

    await waitFor(
      () => {
        const raw = new URLSearchParams(window.location.hash.slice(1)).get('p')
        expect(raw).not.toBeNull()
        const profile: unknown = JSON.parse(raw ?? '{}')
        expect(profile).toMatchObject({
          a: 45,
          c: ['diabetes', 'type 2'],
        })
      },
      { timeout: 3000 },
    )
  })

  it('restores the profile on back and forward navigation', async () => {
    window.history.replaceState(
      null,
      '',
      '#/match?p=' + encodeURIComponent(JSON.stringify({ a: 30 })),
    )
    render(<MatchPage />)
    expect(screen.getByLabelText('Age (years)')).toHaveValue(30)

    window.location.hash =
      '#/match?p=' + encodeURIComponent(JSON.stringify({ a: 60, s: 'male' }))
    await waitFor(() =>
      expect(screen.getByLabelText('Age (years)')).toHaveValue(60),
    )

    window.history.back()
    await waitFor(() =>
      expect(screen.getByLabelText('Age (years)')).toHaveValue(30),
    )

    window.history.forward()
    await waitFor(() =>
      expect(screen.getByLabelText('Age (years)')).toHaveValue(60),
    )
  })

  it('copies a link without notes by default and with notes when checked', async () => {
    mockApi()
    const user = userEvent.setup()
    const writeText = vi.fn<(text: string) => Promise<void>>(async () => {})
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText },
      configurable: true,
    })
    render(<MatchPage />)

    await user.type(screen.getByLabelText('Age (years)'), '45')
    await user.type(
      screen.getByLabelText('Free-text notes'),
      'a private note',
    )

    await user.click(screen.getByRole('button', { name: 'Copy link' }))
    expect(writeText).toHaveBeenCalledTimes(1)
    const withoutNotes = writeText.mock.calls[0][0] as string
    expect(withoutNotes).not.toContain('private')
    expect(withoutNotes).toContain('%22a%22%3A45')

    await user.click(screen.getByLabelText('Include notes in link'))
    await user.click(screen.getByRole('button', { name: 'Copy link' }))
    const withNotes = writeText.mock.calls[1][0] as string
    expect(withNotes).toContain('private')
    expect(withNotes).toContain('note')

    expect(await screen.findByText('Link copied.')).toBeInTheDocument()
    expect(
      screen.getByText(
        'The link contains the profile you entered - share it only if that is okay.',
      ),
    ).toBeInTheDocument()
  })
})
