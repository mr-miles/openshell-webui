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
  cpuPercent: 12.5,
  memoryBytes: 512 * 1024 * 1024,
  memoryLimitBytes: 2 * 1024 * 1024 * 1024,
  netRxBytes: 5_000_000,
  netTxBytes: 1_200,
  blockReadBytes: 10,
  blockWriteBytes: 20,
  diskAllocatedBytes: 1024 * 1024 * 1024,
  diskSizeBytes: 4 * 1024 * 1024 * 1024,
}

const header = (name: RegExp) => screen.queryByRole('columnheader', { name })

describe('WorkloadsTable', () => {
  it('asks the backend for one sandbox and shows a VM with its figures', async () => {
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
    expect(header(/VM/)).toBeInTheDocument()
    expect(header(/vsock I\/O/)).toBeInTheDocument()
    expect(header(/Block I\/O/)).toBeInTheDocument()
    expect(header(/Disk \(host\)/)).toBeInTheDocument()
    expect(header(/PIDs/)).not.toBeInTheDocument()
    expect(screen.getByText('512 MB / 2.0 GB')).toBeInTheDocument()
    expect(screen.getByText('1.0 GB / 4.0 GB')).toBeInTheDocument()
  })

  it('keeps the Docker columns for containers', async () => {
    const container: Workload = {
      ...vm,
      role: 'workload',
      diskAllocatedBytes: undefined,
      diskSizeBytes: undefined,
      blockReadBytes: undefined,
      blockWriteBytes: undefined,
      pids: 7,
    }
    server.use(
      http.get('/api/local/workloads', () =>
        HttpResponse.json({ source: 'docker', workloads: [container] }),
      ),
    )
    renderApp(<WorkloadsTable />)

    expect(await screen.findByRole('columnheader', { name: /Container/ })).toBeInTheDocument()
    expect(header(/Net I\/O/)).toBeInTheDocument()
    expect(header(/PIDs/)).toBeInTheDocument()
    expect(header(/Disk/)).not.toBeInTheDocument()
    expect(screen.getByText('7')).toBeInTheDocument()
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
