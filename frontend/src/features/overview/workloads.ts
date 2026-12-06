import { useAbout } from '@/api/queries'
import type { MetricsSource, Workload } from '@/api/types'

// Older backends send no workspace; OpenShell names containers
// "openshell-<workspace>--<sandbox>-<id>[-supervisor]", which gives it too.
export const workspaceOf = (w: Workload) =>
  w.workspace || w.name.match(/^openshell-(.+?)--/)?.[1] || 'default'

/** How the UI names a source's workloads. */
export const sourceWords = (source: MetricsSource | undefined) =>
  source === 'http'
    ? {
        plural: 'VMs',
        title: 'Local VMs',
        description: "Sandbox VMs of this machine's compute driver, from its metrics stream.",
        detail: "Live figures from the compute driver's metrics stream.",
        empty: 'No sandbox VMs.',
        column: 'VM',
      }
    : {
        plural: 'Containers',
        title: 'Local containers',
        description: "OpenShell-managed containers on this machine's Docker engine.",
        detail: 'Live stats from the local Docker engine.',
        empty: 'No OpenShell containers.',
        column: 'Container',
      }

/**
 * The words for the configured source. A loaded list names its source; until
 * then, and when the list failed, the WebUI's configuration does.
 */
export function useSourceWords(source?: MetricsSource) {
  const about = useAbout()
  return sourceWords(source ?? about.data?.metrics_source)
}
