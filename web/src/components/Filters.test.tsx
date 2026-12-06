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
  it('tabulates through every enabled control in order', async () => {
    const user = userEvent.setup()
    render(<FilterHarness />)

    await user.tab()
    expect(screen.getByLabelText('Status')).toHaveFocus()
    await user.tab()
    expect(screen.getByLabelText('Phase')).toHaveFocus()
    await user.tab()
    expect(screen.getByLabelText('Country')).toHaveFocus()
    await user.tab()
    expect(screen.getByLabelText('Age (years)')).toHaveFocus()
    await user.tab()
    expect(screen.getByLabelText('Sex')).toHaveFocus()
  })

  it('activates Clear filters from the keyboard and resets every control', async () => {
    const user = userEvent.setup()
    render(
      <FilterHarness
        initial={{ ...EMPTY_FILTERS, status: 'RECRUITING', age: '40', sex: 'female' }}
      />,
    )

    expect(screen.getByText('Status: Recruiting')).toBeInTheDocument()
    expect(screen.getByText('Age: 40 years')).toBeInTheDocument()
    expect(screen.getByText('Sex: Female')).toBeInTheDocument()

    // Tab order: status, phase, country, age, sex, then the clear button.
    for (let stop = 0; stop < 6; stop += 1) await user.tab()
    const clear = screen.getByRole('button', { name: 'Clear filters' })
    expect(clear).toHaveFocus()

    await user.keyboard('{Enter}')

    expect(screen.queryByText('Status: Recruiting')).not.toBeInTheDocument()
    expect(screen.queryByText('Age: 40 years')).not.toBeInTheDocument()
    expect(screen.queryByText('Sex: Female')).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Clear filters' })).not.toBeInTheDocument()
    expect(screen.getByLabelText('Status')).toHaveValue('')
    expect(screen.getByLabelText('Age (years)')).toHaveValue(null)
    expect(screen.getByLabelText('Sex')).toHaveValue('')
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

  it('keeps age and sex out of the q text while listing them as active', async () => {
    const user = userEvent.setup()
    render(<FilterHarness />)

    const age = screen.getByLabelText('Age (years)')
    await user.clear(age)
    await user.type(age, '40')
    await user.selectOptions(screen.getByLabelText('Sex'), 'female')

    expect(screen.getByText('Age: 40 years')).toBeInTheDocument()
    expect(screen.getByText('Sex: Female')).toBeInTheDocument()
    // The q debug panel shows only the free-text query: age and sex are
    // request parameters, not query clauses.
    expect(screen.getByText('diabetes')).toBeInTheDocument()
  })
})
