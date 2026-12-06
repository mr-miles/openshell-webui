import { describe, expect, it } from 'vitest'

import { formatBytePair, formatPercent, memoryShare, sourceWords, workspaceOf } from '../workloads'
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

describe('figures', () => {
  it('formats percentages and byte pairs, and leaves unknown ones empty', () => {
    expect(formatPercent(12.46)).toBe('12.5%')
    expect(formatPercent(undefined)).toBe('')
    expect(formatBytePair(512 * 1024 * 1024, 2 * 1024 ** 3)).toBe('512 MB / 2.0 GB')
    expect(formatBytePair(1536, undefined)).toBe('1.5 KB')
    expect(formatBytePair(undefined, 10)).toBe('')
  })
  it('sorts memory by its share of the limit', () => {
    expect(memoryShare(workload({ memoryBytes: 1, memoryLimitBytes: 4 }))).toBe(0.25)
    expect(memoryShare(workload({ memoryBytes: 1 }))).toBe(-1)
  })
})
