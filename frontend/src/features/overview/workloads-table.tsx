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
import {
  formatBytePair,
  formatPercent,
  memoryShare,
  sourceWords,
  useSourceWords,
  workspaceOf,
} from './workloads'

const col = columnsFor<Workload>()

type Words = ReturnType<typeof sourceWords>

const figure = (text: string) => (
  <span className="tabular-nums">{text || <span className="text-muted-foreground">—</span>}</span>
)

const hinted = (label: string, hint: string) => () => <span title={hint}>{label}</span>

const columns = (words: Words, rows: Workload[]) => [
  col.accessor('name', {
    header: words.column,
    cell: ({ row }) => (
      <TruncatedText
        value={row.original.name}
        display={middleTruncate(row.original.name, 28)}
        what={`${words.column.toLowerCase()} name`}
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
  col.accessor((w) => w.cpuPercent ?? -1, {
    id: 'cpu',
    header: hinted('CPU', 'Percent of one host core'),
    cell: ({ row }) => figure(formatPercent(row.original.cpuPercent)),
  }),
  col.accessor(memoryShare, {
    id: 'mem',
    header: 'Memory',
    cell: ({ row }) => (
      <span title={formatPercent(memoryShare(row.original) * 100)}>
        {figure(formatBytePair(row.original.memoryBytes, row.original.memoryLimitBytes))}
      </span>
    ),
    meta: { className: 'hidden @xl/table:table-cell' },
  }),
  col.accessor((w) => (w.netRxBytes ?? 0) + (w.netTxBytes ?? 0), {
    id: 'net',
    header: hinted(words.network, words.networkHint),
    cell: ({ row }) => figure(formatBytePair(row.original.netRxBytes, row.original.netTxBytes)),
    meta: { className: 'hidden @3xl/table:table-cell' },
  }),
  ...(rows.some((w) => w.blockReadBytes !== undefined)
    ? [
        col.accessor((w) => (w.blockReadBytes ?? 0) + (w.blockWriteBytes ?? 0), {
          id: 'block',
          header: hinted('Block I/O', 'Bytes read / written on host block devices'),
          cell: ({ row }) =>
            figure(formatBytePair(row.original.blockReadBytes, row.original.blockWriteBytes)),
          meta: { className: 'hidden @3xl/table:table-cell' },
        }),
      ]
    : []),
  ...(rows.some((w) => w.diskAllocatedBytes !== undefined)
    ? [
        col.accessor((w) => w.diskAllocatedBytes ?? -1, {
          id: 'disk',
          header: hinted(words.disk, words.diskHint),
          cell: ({ row }) =>
            figure(formatBytePair(row.original.diskAllocatedBytes, row.original.diskSizeBytes)),
          meta: { className: 'hidden @3xl/table:table-cell' },
        }),
      ]
    : []),
  ...(rows.some((w) => w.pids !== undefined)
    ? [
        col.accessor((w) => w.pids ?? -1, {
          id: 'pids',
          header: 'PIDs',
          cell: ({ row }) => figure(row.original.pids?.toString() ?? ''),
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
          columns={columns(words, workloads)}
          getRowId={(w) => w.id}
          empty={words.empty}
          initialSorting={[{ id: 'sandbox', desc: false }]}
        />
      )}
    </QueryView>
  )
}
