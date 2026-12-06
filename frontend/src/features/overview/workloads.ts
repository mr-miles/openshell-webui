import { useAbout } from '@/api/queries'
import type { MetricsSource, Workload } from '@/api/types'
import { formatBytes } from '@/lib/path'

// Older backends send no workspace; OpenShell names containers
// "openshell-<workspace>--<sandbox>-<id>[-supervisor]", which gives it too.
export const workspaceOf = (w: Workload) =>
  w.workspace || w.name.match(/^openshell-(.+?)--/)?.[1] || 'default'

/** How the UI names a source's workloads and figures. */
export const sourceWords = (source: MetricsSource | undefined) =>
  source === 'http'
    ? {
        plural: 'VMs',
        title: 'Local VMs',
        description: "Sandbox VMs of this machine's compute driver, from its metrics stream.",
        detail: "Live figures from the compute driver's metrics stream.",
        empty: 'No sandbox VMs.',
        column: 'VM',
        network: 'vsock I/O',
        networkHint:
          "Bytes received / sent over vsock: all of the VM's traffic with the host, including OpenShell's own.",
        disk: 'Disk (host)',
        diskHint:
          "Host space allocated to the VM's disk / the disk's size. Space the guest frees stays allocated.",
      }
    : {
        plural: 'Containers',
        title: 'Local containers',
        description: "OpenShell-managed containers on this machine's Docker engine.",
        detail: 'Live stats from the local Docker engine.',
        empty: 'No OpenShell containers.',
        column: 'Container',
        network: 'Net I/O',
        networkHint: 'Bytes received / sent on the network.',
        disk: 'Disk',
        diskHint: 'Disk space used / size.',
      }

/**
 * The words for the configured source. A loaded list names its source; until
 * then, and when the list failed, the WebUI's configuration does.
 */
export function useSourceWords(source?: MetricsSource) {
  const about = useAbout()
  return sourceWords(source ?? about.data?.metrics_source)
}

/** `12.5%`, or empty when unknown. */
export const formatPercent = (n: number | undefined) => (n === undefined ? '' : `${n.toFixed(1)}%`)

/** `512 MB / 2.0 GB`, `512 MB`, or empty when unknown. */
export const formatBytePair = (a: number | undefined, b: number | undefined) => {
  if (a === undefined) return ''
  return b === undefined ? formatBytes(a) : `${formatBytes(a)} / ${formatBytes(b)}`
}

/** Memory used as a share of the limit, for sorting; -1 when unknown. */
export const memoryShare = (w: Workload) =>
  w.memoryBytes !== undefined && w.memoryLimitBytes ? w.memoryBytes / w.memoryLimitBytes : -1
