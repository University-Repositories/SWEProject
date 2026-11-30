import { postJson, request } from './auth'
import type { CreateReportRequest } from './generated/CreateReportRequest'
import type { Report } from './generated/Report'

export async function createReport(payload: CreateReportRequest): Promise<Report> {
  const response = await request('/api/reports', postJson(payload))
  return (await response.json()) as Report
}

export async function listMyReports(): Promise<Report[]> {
  const response = await request('/api/reports')
  const data = (await response.json()) as Report[] | { reports: Report[] }
  return Array.isArray(data) ? data : data.reports
}
