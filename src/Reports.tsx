import { useEffect, useMemo, useState } from 'react';
import { compareAudits, listAudits, type AuditComparison, type Job } from './ipc';
import { downloadReport, filterReportRows, reportJobIncomplete, reportRows, type ReportFilter, type ReportFormat } from './reportExport';

const formats: ReportFormat[] = ['json', 'markdown', 'html', 'xml', 'csv', 'sarif'];
const choices = (values: string[]) => [...new Set(values)].sort();
export function Reports() {
  const [jobs, setJobs] = useState<Job[]>([]);
  const [selected, setSelected] = useState('');
  const [all, setAll] = useState(false);
  const [filter, setFilter] = useState<ReportFilter>({});
  const [query, setQuery] = useState('');
  const [anonymize, setAnonymize] = useState(true);
  const [error, setError] = useState('');
  const [baseId, setBaseId] = useState('');
  const [compareId, setCompareId] = useState('');
  const [comparison, setComparison] = useState<AuditComparison | null>(null);
  const [comparing, setComparing] = useState(false);
  useEffect(() => { let active = true; listAudits().then(value => { if (active) setJobs(value); })
    .catch(() => { if (active) setError('No se pudieron cargar los informes guardados.'); });
    return () => { active = false; }; }, []);
  const job = jobs.find(item => item.id === selected) ?? jobs[0];
  const targets = all ? jobs : job ? [job] : [];
  const rawRows = useMemo(() => reportRows(targets), [targets]);
  const matches = filterReportRows(rawRows, filter);
  const rows = matches.filter(row => !query || [row.description, row.evidence, row.cause, row.recommendation, row.file, row.engine, ...row.engines, ...row.ruleIds]
    .some(value => value.toLowerCase().includes(query.toLowerCase())));
  const set = (key: keyof ReportFilter, value: string) => setFilter(current => ({ ...current, [key]: value || undefined }));
  const select = (label: string, key: keyof ReportFilter, values: string[]) => <label key={key}>{label}<select value={filter[key] ?? ''} onChange={e => set(key, e.target.value)}>
    <option value="">All</option>{values.map(value => <option key={value}>{value}</option>)}</select></label>;
  const projectJobs = jobs.filter(item => item.plan.projectId === (job?.plan.projectId ?? -1));
  const runComparison = async () => {
    setComparing(true);
    setError('');
    try {
      setComparison(await compareAudits(baseId, compareId));
    } catch {
      setComparison(null);
      setError('No se pudo comparar. Elige dos auditorías del mismo proyecto.');
    } finally {
      setComparing(false);
    }
  };
  return <><h1>Informes de seguridad</h1>
    <p className="notice">Informes basados exclusivamente en resultados guardados. Por defecto se anonimizan nombres, rutas e identificadores y se redactan secretos detectables. Datos ausentes se indican como no disponibles.</p>
    {error && <p role="alert" className="error">{error}</p>}
    {!jobs.length ? <section className="empty panel"><h2>{error ? 'Estado de los informes no disponible.' : 'No hay informes guardados.'}</h2><p>La ausencia de informes no indica una auditoría limpia.</p></section> :
      <section className="panel preferences">
        {projectJobs.length > 1 && <section className="panel">
          <h2>Compare audit history</h2>
          <p>Pairwise comparison uses stored results only. Line shifts are ignored; reappearance needs at least three runs.</p>
          <div className="flex flex-wrap gap-3">
            <label>Baseline<select value={baseId} onChange={event => setBaseId(event.target.value)}>
              <option value="">Select baseline</option>{projectJobs.map(item => <option key={item.id} value={item.id}>{item.state} · {item.id.slice(0, 8)}</option>)}
            </select></label>
            <label>Compared audit<select value={compareId} onChange={event => setCompareId(event.target.value)}>
              <option value="">Select audit</option>{projectJobs.map(item => <option key={item.id} value={item.id}>{item.state} · {item.id.slice(0, 8)}</option>)}
            </select></label>
            <button className="secondary" disabled={comparing || !baseId || !compareId || baseId === compareId}
              onClick={() => void runComparison()}>{comparing ? 'Comparing…' : 'Compare'}</button>
          </div>
          {comparison && <>
            <p role="status">{comparison.added.length} new · {comparison.resolved.length} resolved · {comparison.severityChanges.length} severity changes · {comparison.confidenceChanges.length} confidence changes</p>
            {comparison.coverage.some(item => item.incomplete) && <p className="error">INCOMPLETE: missing or unsuccessful engine results prevent reliable resolution claims.</p>}
            <div className="grid gap-2">{[
              ...comparison.added.map(item => ({ label: 'New', item })),
              ...comparison.resolved.map(item => ({ label: 'Resolved', item })),
            ].map(({ label, item }, index) => <article className="notice" key={`${label}-${item.engine}-${item.ruleId}-${index}`}>
              <strong>{label} · {item.engine} · {item.ruleId}</strong>
              <p>{item.description} · {item.path} · {item.cwe ?? 'CWE unavailable'}</p>
            </article>)}</div>
            {!!comparison.severityChanges.length && <p>Severity updates: {comparison.severityChanges.map(item => `${item.ruleId}: ${item.before} → ${item.after}`).join('; ')}</p>}
            {!!comparison.confidenceChanges.length && <p>Confidence updates: {comparison.confidenceChanges.map(item => `${item.ruleId}: ${item.before} → ${item.after}`).join('; ')}</p>}
            <p>Reappeared classification is unavailable with only a pairwise comparison.</p>
          </>}
        </section>}
        <label><input type="checkbox" checked={all} onChange={e => setAll(e.target.checked)} />Show/export all jobs ({jobs.length})</label>
        <label>Audit<select value={job?.id ?? ''} onChange={event => setSelected(event.target.value)}>{jobs.map(item => <option key={item.id} value={item.id}>{item.plan.project} · {item.state} · {item.id.slice(0, 8)}</option>)}</select></label>
        <label>Search findings<input value={query} onChange={e => setQuery(e.target.value)} placeholder="Description, evidence, file…" /></label>
        <div className="grid gap-3 sm:grid-cols-2">
          {select('Severity', 'severity', choices(rawRows.map(row => row.severity)))}
          {select('Engine', 'engine', choices(rawRows.flatMap(row => row.engines)))}
          {select('Category / technology', 'category', choices(rawRows.map(row => row.category)))}
          {select('Review status', 'review', choices(rawRows.map(row => row.review ?? 'unreviewed')))}
        </div>
        <label><input type="checkbox" checked={anonymize} onChange={e => setAnonymize(e.target.checked)} />Anonymize and redact secrets (recommended)</label>
        <h2>Finding summary</h2><p>{rows.length} unique matching finding(s) of {rawRows.length} unique stored finding(s).</p>
        <div className="actions flex-wrap">{formats.map(format => <button className="secondary" key={format} onClick={() => downloadReport(targets, format, anonymize, { ...filter, query: query || undefined })}>{format.toUpperCase()}</button>)}
          {choices(rawRows.map(row => row.category)).map(category => <button className="secondary" key={`category-${category}`}
            onClick={() => downloadReport(targets, 'json', anonymize, { ...filter, category, query: query || undefined })}>Export: {category}</button>)}</div>
        <p>Partial, failed, blocked, and unavailable engine results are explicitly incomplete and require review; zero findings in an export is not proof of absence. Export includes methodology and limitations. HTML supports browser print-to-PDF.</p>
        <div className="grid gap-3">{rows.map(row => <article className="notice" key={`${row.engines.join('|')}-${row.ruleIds.join('|')}-${row.file}-${row.line}-${row.description}`}>
          <strong>{row.severity} · {row.description}</strong><p>{row.engines.join(', ')} · rules {row.ruleIds.join(', ')} · {row.category} · {row.review ?? 'unreviewed'} · {row.confidence}</p>
          <p>{row.file}:{row.line} · CWE: {row.cwe ?? 'Unavailable'}</p>
          <p>Technologies: {row.technologies.join(', ') || 'Unavailable'}</p>
          <p>Evidence: {row.evidence}</p><p>Cause: {row.cause}</p><p>{row.recommendation}</p>
        </article>)}</div>
        {error ? <p className="error" role="status">INCOMPLETE: report inventory could not be loaded; current scope may be incomplete.</p>
          : targets.some(reportJobIncomplete) &&
          <p className="error" role="status">INCOMPLETE: at least one selected job or engine has a partial, failed, blocked, errored, or unavailable result.</p>}
      </section>}
  </>;
}
