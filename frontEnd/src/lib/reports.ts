import type { Report } from '../api/generated/Report'
import type { ReportStatus } from '../api/generated/ReportStatus'

// The newest report on each credit, so a link shows whether it was already reported.
export function reportsByCredit(reports: Report[]): Record<string, ReportStatus> {
  const byCredit: Record<string, ReportStatus> = {}
  const newestFirst = [...reports].sort((a, b) => b.createdAt.localeCompare(a.createdAt))
  for (const report of newestFirst) {
    if (report.creditId && !(report.creditId in byCredit)) {
      byCredit[report.creditId] = report.status
    }
  }
  return byCredit
}
