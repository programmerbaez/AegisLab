import type { Finding, Job } from './ipc';

export type ReportFormat = 'json' | 'markdown' | 'html' | 'xml' | 'csv' | 'sarif';
export type ReportFilter = { severity?: string; engine?: string; category?: string; review?: string; query?: string };
export type ReportRow = Finding & { jobId: string; engine: string; engines: string[]; ruleIds: string[]; category: string };
const redact = (text: string, anonymize = false) => text
  .replace(anonymize ? /(^|[\s([=:'",])(?:\/(?:Users|home|private|tmp|Volumes)\/[^\s"'<>),;]*|[A-Za-z]:\\(?:Users\\)?[^\s"'<>),;]*)/gi : /$^/g, '$1[ANONYMIZED]')
  .replace(/\b(?:password|passwd|pwd|secret|token|api[_-]?key|authorization)\b\s*[:=]\s*["']?[^"' \t,;]+/gi, '[REDACTED]')
  .replace(/\b(?:Bearer|Basic)\s+[A-Za-z0-9._~+/=-]+/gi, '[REDACTED]')
  .replace(/\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}\b/gi, '[REDACTED]');
function sanitize(value: unknown, anonymize = false, key = ''): unknown {
  if (anonymize && /^(?:path|file|filename|filepath|directory)$/i.test(key) && typeof value === 'string') return '[ANONYMIZED]';
  if (typeof value === 'string') return redact(value, anonymize);
  if (Array.isArray(value)) return value.map(item => sanitize(item, anonymize));
  if (value && typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([childKey, item]) => [childKey, sanitize(item, anonymize, childKey)]));
  return value;
}
const esc = (value: unknown) => String(value ?? '').replace(/[<>&'"]/g, c => ({ '<': '&lt;', '>': '&gt;', '&': '&amp;', "'": '&apos;', '"': '&quot;' })[c]!);
const md = (value: unknown) => redact(String(value ?? '')).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
  .replace(/[\\`*_{}[\]()#+.!|>-]/g, '\\$&').replace(/\n/g, ' ');
const csv = (value: unknown) => {
  let text = redact(String(value ?? ''));
  if (/^[\s]*[=+\-@]/.test(text)) text = `'${text}`;
  return `"${text.replace(/"/g, '""')}"`;
};
export function reportRows(jobs: Job[]): ReportRow[] {
  const grouped = new Map<string, ReportRow>();
  for (const job of jobs) for (const result of job.results) for (const finding of result.findings ?? []) {
    const category = finding.technologies.join(', ') || 'Unavailable';
    const normalize = (value: string) => value.trim().toLowerCase().replace(/\s+/g, ' ');
    const key = [job.id, normalize(finding.severity), normalize(finding.file), finding.line, normalize(finding.description),
      normalize(category), normalize(finding.cwe ?? ''), normalize(finding.review ?? 'unreviewed'),
      normalize(finding.evidence), normalize(finding.cause), normalize(finding.recommendation)].join('\u0000');
    const existing = grouped.get(key);
    if (existing) {
      if (!existing.engines.includes(result.engine)) existing.engines.push(result.engine);
      if (!existing.ruleIds.includes(finding.id)) existing.ruleIds.push(finding.id);
    } else grouped.set(key, { ...finding, jobId: job.id, engine: result.engine, engines: [result.engine], ruleIds: [finding.id], category });
  }
  return [...grouped.values()];
}
export function filterReportRows(rows: ReportRow[], filter: ReportFilter): ReportRow[] {
  return rows.filter(row => (!filter.severity || row.severity === filter.severity)
    && (!filter.engine || row.engines.includes(filter.engine)) && (!filter.category || row.category === filter.category)
    && (!filter.review || (row.review ?? 'unreviewed') === filter.review)
    && (!filter.query || [row.description, row.evidence, row.cause, row.recommendation, row.file, row.engine, ...row.engines, ...row.ruleIds]
      .some(value => value.toLowerCase().includes(filter.query!.toLowerCase()))));
}
export function reportJobIncomplete(job: Job) {
  const completedEngines = new Set(job.results.filter(result => result.state === 'completed' && !result.error).map(result => result.engine));
  const missingEngine = job.plan.engines.some(engine => !completedEngines.has(engine.id));
  return job.state !== 'completed' || missingEngine || job.results.some(result => result.state !== 'completed' || result.error);
}
function status(job: Job) {
  const partial = reportJobIncomplete(job);
  return partial ? 'INCOMPLETE / REVIEW REQUIRED' : 'COMPLETED; review findings for assessment';
}
function safeJob(job: Job, anonymize: boolean, index: number): unknown {
  if (!anonymize) return sanitize(job) as Job;
  return {
    id: `[ANONYMIZED-${index + 1}]`,
    state: job.state,
    progress: job.progress,
    elapsedMs: job.elapsedMs,
    plan: {
      id: `[ANONYMIZED-${index + 1}]`,
      projectId: 0,
      project: '[ANONYMIZED]',
      path: '[ANONYMIZED]',
      profile: job.plan.profile,
      engines: job.plan.engines.map(engine => ({ id: engine.id, version: engine.version })),
      concurrency: job.plan.concurrency,
    },
    results: job.results.map(result => ({
      engine: result.engine,
      state: result.state,
      passed: result.passed,
      metrics: result.metrics,
      elapsedMs: result.elapsedMs,
    })),
  };
}
export function serializeReport(input: Job | Job[], format: ReportFormat, anonymize = true, filter: ReportFilter = {}): string {
  const sourceJobs = Array.isArray(input) ? input : [input];
  const matchingRows = filterReportRows(reportRows(sourceJobs), filter);
  const jobs = sourceJobs.map((job, index) => safeJob(job, anonymize, index) as Job);
  const rows = matchingRows.map(row => {
    const safe = sanitize(row, anonymize) as ReportRow;
    if (anonymize) safe.jobId = `[ANONYMIZED-${sourceJobs.findIndex(job => job.id === row.jobId) + 1}]`;
    return safe;
  });
  const summary = jobs.map(job => `${job.plan.project} · ${job.state} · ${status(job)} · ${job.results.length} engine results`).join('; ');
  const metadata = jobs.map(job => ({
    id: job.id, state: job.state, completeness: status(job), progress: job.progress, elapsedMs: job.elapsedMs,
    plan: job.plan, results: job.results.map(result => {
      const metadataResult = { ...result };
      delete metadataResult.findings;
      return metadataResult;
    }),
  }));
  if (format === 'json') return JSON.stringify({ methodology: 'Export of stored AegisLab result metadata and filtered, deduplicated findings.', limitations: 'No absent fields are inferred. Partial, failed, blocked and unavailable results require review.', jobs: metadata, findings: rows }, null, 2);
  if (format === 'csv') {
    const headers = ['recordType', 'jobId', 'jobState', 'completeness', 'engines', 'ruleIds', 'category', 'severity', 'confidence', 'review', 'cwe', 'file', 'line', 'description', 'technologies', 'evidence', 'cause', 'recommendation'];
    return [headers, ...jobs.map(job => ['job', job.id, job.state, status(job), '', '', '', '', '', '', '', '', '', '', '', '', '', '']),
      ...rows.map(f => {
        const jobIndex = sourceJobs.findIndex(job => job.id === f.jobId);
        return ['finding', jobs[jobIndex]?.id ?? f.jobId, sourceJobs[jobIndex]?.state ?? 'Unavailable',
          jobs[jobIndex] ? status(jobs[jobIndex]) : 'Unavailable', f.engines.join('; '), f.ruleIds.join('; '), f.category, f.severity,
          f.confidence, f.review ?? 'unreviewed', f.cwe ?? 'Unavailable', f.file, f.line, f.description, f.technologies.join('; '), f.evidence, f.cause, f.recommendation];
      })]
    .map(row => row.map(csv).join(',')).join('\r\n');
  }
  if (format === 'xml') return `<?xml version="1.0" encoding="UTF-8"?><report><summary>${esc(summary)}</summary><methodology>Stored results only; partial states preserved.</methodology><findings>${rows.map(f => `<finding><ruleIds>${esc(f.ruleIds.join(', '))}</ruleIds><engines>${f.engines.map(engine => `<engine>${esc(engine)}</engine>`).join('')}</engines><category>${esc(f.category)}</category><technologies>${f.technologies.map(item => `<technology>${esc(item)}</technology>`).join('')}</technologies><severity>${esc(f.severity)}</severity><review>${esc(f.review ?? 'unreviewed')}</review><cwe>${esc(f.cwe ?? 'Unavailable')}</cwe><file>${esc(f.file)}</file><line>${esc(f.line)}</line><description>${esc(f.description)}</description><evidence>${esc(f.evidence)}</evidence><cause>${esc(f.cause)}</cause><recommendation>${esc(f.recommendation)}</recommendation></finding>`).join('')}</findings></report>`;
  if (format === 'sarif') return JSON.stringify({ $schema: 'https://json.schemastore.org/sarif-2.1.0.json', version: '2.1.0', runs: [{ tool: { driver: { name: 'AegisLab' } },
    invocations: jobs.map(job => ({ executionSuccessful: !reportJobIncomplete(job) })),
     results: rows.map(f => ({ ruleId: f.ruleIds[0], level: /critical|high/i.test(f.severity) ? 'error' : /medium/i.test(f.severity) ? 'warning' : 'note',
       message: { text: redact(f.description) }, properties: { ruleIds: f.ruleIds, engines: f.engines, severity: f.severity, category: f.category, review: f.review ?? 'unreviewed', confidence: f.confidence,
         evidence: f.evidence, cause: f.cause, recommendation: f.recommendation, technologies: f.technologies },
      locations: [{ physicalLocation: { artifactLocation: { uri: f.file }, region: { startLine: f.line } } }] })) }] }, null, 2);
  const text = `# AegisLab security report\n\n## Summary\n${md(summary)}\n\n## Methodology and limitations\nExports stored AegisLab job and finding data. Duplicates are grouped by normalized severity, location, description, category, and CWE; contributing engines and rule IDs are retained. Missing fields are marked Unavailable; no CVE, CVSS, scores, or timestamps are inferred. Partial, failed, blocked, or unavailable results do not indicate a clean audit.\n\n## Findings (${rows.length})\n${rows.map(f => `### ${md(f.severity)} — ${md(f.description)}\nEngines: ${md(f.engines.join(', '))} · Rule IDs: ${md(f.ruleIds.join(', '))} · Category: ${md(f.category)} · Review: ${md(f.review ?? 'unreviewed')} · Confidence: ${md(f.confidence)} · CWE: ${md(f.cwe ?? 'Unavailable')} · Location: ${md(f.file)}:${f.line}\n\nTechnologies: ${md(f.technologies.join(', '))}\n\nEvidence: ${md(f.evidence)}\n\nCause: ${md(f.cause)}\n\nRecommendation: ${md(f.recommendation)}`).join('\n\n') || 'No findings in the selected export; this is not proof of absence.'}`;
  if (format === 'markdown') return text;
  return `<!doctype html><html><head><meta charset="utf-8"><title>AegisLab report</title><style>body{font:16px/1.5 system-ui;max-width:900px;margin:3rem auto;padding:0 1rem;color:#14213b}h1,h2{color:#2159d8}@media print{button{display:none}}</style></head><body><button onclick="window.print()">Print / Save as PDF</button><h1>AegisLab security report</h1><p>${esc(summary)}</p><h2>Methodology and limitations</h2><p>Stored results only; duplicates grouped by normalized severity/location/description/category/CWE. Missing fields are Unavailable. Partial/failed/blocked results are not clean. No CVE, CVSS, scores, or timestamps inferred.</p><h2>Findings (${rows.length})</h2>${rows.map(f => `<article><h3>${esc(f.severity)} — ${esc(f.description)}</h3><p>Engines: ${esc(f.engines.join(', '))} · Rule IDs: ${esc(f.ruleIds.join(', '))} · Category: ${esc(f.category)} · Review: ${esc(f.review ?? 'unreviewed')} · Confidence: ${esc(f.confidence)} · CWE: ${esc(f.cwe ?? 'Unavailable')}</p><p>${esc(f.file)}:${esc(f.line)}</p><p>Technologies: ${esc(f.technologies.join(', '))}</p><p>Evidence: ${esc(f.evidence)}</p><p>Cause: ${esc(f.cause)}</p><p>${esc(f.recommendation)}</p></article>`).join('') || '<p>No findings in selected export; not proof of absence.</p>'}</body></html>`;
}
export function downloadReport(jobs: Job | Job[], format: ReportFormat, anonymize = true, filter: ReportFilter = {}) {
  const mime: Record<ReportFormat, string> = { json: 'application/json', markdown: 'text/markdown', html: 'text/html', xml: 'application/xml', csv: 'text/csv', sarif: 'application/sarif+json' };
  const blob = new Blob([serializeReport(jobs, format, anonymize, filter)], { type: `${mime[format]};charset=utf-8` });
  const url = URL.createObjectURL(blob), link = document.createElement('a');
  link.href = url; link.download = `aegislab-report.${format === 'markdown' ? 'md' : format}`; link.click(); URL.revokeObjectURL(url);
}
