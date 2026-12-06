import { describe, expect, it } from 'vitest'

import { sourceWords, workspaceOf } from '../workloads'
import type { Workload } from '@/api/types'

const workload = (extra: Partial<Workload>): Workload => ({
  id: '1',
  name: 'openshell-team-a--web-aa27aa8c-supervisor',
  image: 'x',
  state: 'running',
  status: 'Up',
  sandbox: 'web',
  role: 'supervisor',
  ...extra,
})

describe('workspaceOf', () => {
  it('prefers the workspace the backend reports', () => {
    expect(workspaceOf(workload({ workspace: 'prod' }))).toBe('prod')
  })
  it('falls back to the container name, then to default', () => {
    expect(workspaceOf(workload({}))).toBe('team-a')
    expect(workspaceOf(workload({ name: 'something-else' }))).toBe('default')
  })
})

describe('sourceWords', () => {
  it('names containers for Docker and VMs for a driver stream', () => {
    expect(sourceWords('docker').plural).toBe('Containers')
    expect(sourceWords(undefined).plural).toBe('Containers')
    expect(sourceWords('http').plural).toBe('VMs')
  })
})
