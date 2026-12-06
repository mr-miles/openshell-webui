import { Link } from 'react-router'

import type { WorkloadFilter } from '@/api/client'
import { useWorkloads } from '@/api/queries'
import type { Workload } from '@/api/types'
import { columnsFor } from '@/components/common/columns'
import { DataTable } from '@/components/common/data-table'
import { QueryView } from '@/components/common/query-view'
import { StatusBadge } from '@/components/common/status-badge'
import { TruncatedText } from '@/components/common/truncated-text'
import { middleTruncate } from '@/lib/format'
import { sandboxHref } from '@/lib/sandbox'
import { useSourceWords, workspaceOf } from './workloads'

const col = columnsFor<Workload>()

const columns = (nameHeader: string, withDisk: boolean, withPids: boolean) => [
  col.accessor('name', {
    header: nameHeader,
    cell: ({ row }) => (
      <TruncatedText
        value={row.original.name}
        display={middleTruncate(row.original.name, 28)}
        what={`${nameHeader.toLowerCase()} name`}
      />
    ),
  }),
  col.accessor('sandbox', {
    header: 'Sandbox',
    cell: ({ getValue, row }) =>
      getValue() ? (
        <Link
          to={sandboxHref({ workspace: workspaceOf(row.original), name: getValue() })}
          className="font-medium hover:underline"
        >
          {getValue()}
        </Link>
      ) : (
        <span className="text-muted-foreground">—</span>
      ),
  }),
  col.accessor('role', {
    header: 'Role',
    cell: ({ getValue }) => (
      <StatusBadge tone="neutral" dot={false}>
        {getValue() || 'other'}
      </StatusBadge>
    ),
  }),
  col.accessor('state', {
    header: 'State',
    cell: ({ getValue, row }) => (
      <StatusBadge
        tone={getValue() === 'running' ? 'success' : 'warning'}
        title={row.original.status}
      >
        {getValue()}
      </StatusBadge>
    ),
  }),
  col.accessor((w) => parseFloat(w.cpu ?? '') || 0, {
    id: 'cpu',
    header: 'CPU',
    cell: ({ row }) => <span className="tabular-nums">{row.original.cpu || '—'}</span>,
  }),
  col.accessor((w) => parseFloat(w.memPerc ?? '') || 0, {
    id: 'mem',
    header: 'Memory',
    cell: ({ row }) => <span className="tabular-nums">{row.original.mem || '—'}</span>,
    meta: { className: 'hidden @xl/table:table-cell' },
  }),
  col.accessor('netIO', { header: 'Net I/O', meta: { className: 'hidden @3xl/table:table-cell' } }),
  ...(withDisk
    ? [
        col.accessor('disk', {
          header: 'Disk',
          meta: { className: 'hidden @3xl/table:table-cell' },
        }),
      ]
    : []),
  ...(withPids
    ? [
        col.accessor('pids', {
          header: 'PIDs',
          meta: { className: 'hidden @3xl/table:table-cell' },
        }),
      ]
    : []),
]

/**
 * The local gateway's workloads (containers or VMs, depending on the metrics
 * source), all of them or one workspace's or sandbox's.
 */
export function WorkloadsTable({ filter = {} }: { filter?: WorkloadFilter }) {
  const query = useWorkloads(filter, true)
  const words = useSourceWords(query.data?.source)
  return (
    <QueryView query={query} errorTitle={`${words.column} stats are unavailable`}>
      {({ workloads }) => (
        <DataTable
          data={workloads}
          columns={columns(
            words.column,
            workloads.some((w) => w.disk),
            workloads.some((w) => w.pids),
          )}
          getRowId={(w) => w.id}
          empty={words.empty}
          initialSorting={[{ id: 'sandbox', desc: false }]}
        />
      )}
    </QueryView>
  )
}
