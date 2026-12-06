import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it } from 'vitest'
import type { FilterValues } from '../lib/filters'
import { EMPTY_FILTERS, composeQuery } from '../lib/filters'
import { Filters } from './Filters'

function FilterHarness({ initial = EMPTY_FILTERS }: { initial?: FilterValues }) {
  const [values, setValues] = useState(initial)
  return (
    <Filters
      values={values}
      effectiveQuery={composeQuery('diabetes', values)}
      onChange={setValues}
      onClear={() => setValues(EMPTY_FILTERS)}
    />
  )
}

describe('Filters keyboard support', () => {
  it('tabulates through the enabled selects in order and skips disabled ones', async () => {
    const user = userEvent.setup()
    render(<FilterHarness />)

    await user.tab()
    expect(screen.getByLabelText('Status')).toHaveFocus()
    await user.tab()
    expect(screen.getByLabelText('Phase')).toHaveFocus()
    await user.tab()
    expect(screen.getByLabelText('Country')).toHaveFocus()

    // Age and sex are disabled match-only placeholders: a keyboard user
    // cannot land on them.
    await user.tab()
    expect(screen.getByLabelText('Age')).not.toHaveFocus()
    expect(screen.getByLabelText('Sex')).not.toHaveFocus()
  })

  it('activates Clear filters from the keyboard and resets every select', async () => {
    const user = userEvent.setup()
    render(<FilterHarness initial={{ ...EMPTY_FILTERS, status: 'RECRUITING' }} />)

    expect(screen.getByText('Status: Recruiting')).toBeInTheDocument()

    // Tab order: status, phase, country, then the clear button.
    for (let stop = 0; stop < 4; stop += 1) await user.tab()
    const clear = screen.getByRole('button', { name: 'Clear filters' })
    expect(clear).toHaveFocus()

    await user.keyboard('{Enter}')

    expect(screen.queryByText('Status: Recruiting')).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Clear filters' })).not.toBeInTheDocument()
    expect(screen.getByLabelText('Status')).toHaveValue('')
  })

  it('reflects a selection in the composed query and the active filter list', async () => {
    const user = userEvent.setup()
    render(<FilterHarness />)

    // jsdom does not implement the native select popup (ArrowDown/Enter leave
    // a <select> unchanged here), so selectOptions stands in for the change
    // event a keyboard selection produces; focus is still reached by Tab.
    await user.tab()
    const status = screen.getByLabelText('Status')
    expect(status).toHaveFocus()
    await user.selectOptions(status, 'RECRUITING')

    expect(screen.getByText('Status: Recruiting')).toBeInTheDocument()
    expect(screen.getByText(/status:RECRUITING/)).toBeInTheDocument()
  })
})
