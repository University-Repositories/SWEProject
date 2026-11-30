import { postJson, request } from './auth'
import type { Report } from './generated/Report'

export type ReportDecision = 'upheld' | 'dismissed'

export type ModerationReport = Report & {
  songTitle?: string | null
  artistName?: string | null
  creditName?: string | null
  creditRole?: string | null
  reporterUsername?: string | null
  decision?: ReportDecision | null
  resolvedReason?: string | null
  resolvedAt?: string | null
}

export type ResolveReportRequest = {
  decision: ReportDecision
  reason: string
}

export async function listOpenReports(): Promise<ModerationReport[]> {
  const response = await request('/api/moderation/reports')
  const data = (await response.json()) as ModerationReport[] | { reports: ModerationReport[] }
  return Array.isArray(data) ? data : data.reports
}

export async function resolveReport(
  reportId: string,
  payload: ResolveReportRequest,
): Promise<ModerationReport> {
  const response = await request(
    `/api/moderation/reports/${encodeURIComponent(reportId)}/resolve`,
    postJson(payload),
  )
  return (await response.json()) as ModerationReport
}
