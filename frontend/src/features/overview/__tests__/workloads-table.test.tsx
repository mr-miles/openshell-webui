import { screen } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import { describe, expect, it } from 'vitest'

import { WorkloadsTable } from '../workloads-table'
import type { Workload } from '@/api/types'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

const vm: Workload = {
  id: 'sb-1',
  name: 'demo',
  image: '',
  state: 'running',
  status: 'Up 2 hours',
  sandbox: 'demo',
  workspace: 'team',
  role: 'vm',
  cpu: '12.5%',
  mem: '512MiB / 2GiB',
  memPerc: '25.0%',
  netIO: '5MB / 1.2kB',
  disk: '1GiB / 4GiB',
}

describe('WorkloadsTable', () => {
  it('asks the backend for one sandbox and names VMs for a driver stream', async () => {
    let asked = ''
    server.use(
      http.get('/api/local/workloads', ({ request }) => {
        asked = new URL(request.url).search
        return HttpResponse.json({ source: 'http', workloads: [vm] })
      }),
    )
    renderApp(<WorkloadsTable filter={{ workspace: 'team', sandbox: 'demo' }} />)

    expect(await screen.findByText('12.5%')).toBeInTheDocument()
    expect(asked).toBe('?workspace=team&sandbox=demo')
    expect(screen.getByRole('columnheader', { name: /VM/ })).toBeInTheDocument()
    expect(screen.getByRole('columnheader', { name: /Disk/ })).toBeInTheDocument()
    expect(screen.queryByRole('columnheader', { name: /PIDs/ })).not.toBeInTheDocument()
  })

  it('keeps the Docker columns for containers', async () => {
    server.use(
      http.get('/api/local/workloads', () =>
        HttpResponse.json({
          source: 'docker',
          workloads: [{ ...vm, disk: undefined, role: 'workload', pids: '7' }],
        }),
      ),
    )
    renderApp(<WorkloadsTable />)

    expect(await screen.findByRole('columnheader', { name: /Container/ })).toBeInTheDocument()
    expect(screen.getByRole('columnheader', { name: /PIDs/ })).toBeInTheDocument()
    expect(screen.queryByRole('columnheader', { name: /Disk/ })).not.toBeInTheDocument()
  })

  it('titles a failure by the configured source', async () => {
    server.use(
      http.get('/api/about', () =>
        HttpResponse.json({
          version: '0.1.1',
          repository: 'https://github.com/shaharia-lab/openshell-webui',
          update_check: false,
          update_available: false,
          metrics_source: 'http',
        }),
      ),
      http.get('/api/local/workloads', () =>
        HttpResponse.json({ error: 'no reading from the metrics stream yet' }, { status: 502 }),
      ),
    )
    renderApp(<WorkloadsTable />)

    expect(await screen.findByText('VM stats are unavailable')).toBeInTheDocument()
  })
})
