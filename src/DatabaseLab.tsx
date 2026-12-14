import { useContext, useEffect, useRef, useState } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import { Download, Folder, Laptop, X } from 'lucide-react';
import { Audits, states } from './Audits';
import { approveAudit, cancelAudit, planDatabase, type Job, type Outcome, type Plan, type Project } from './ipc';
import { isLabel, Labels, type Label } from './labels';

const engines = { sqlite: 'SQLite', postgresql: 'PostgreSQL', mysql: 'MySQL' };
const statuses = { passed: 'Superada', failed: 'Fallida', blocked: 'Bloqueada' } as const;
const scope = 'Solo se leen metadatos JSON locales. No se abren bases de datos reales ni se aceptan SQL, credenciales, identificadores o filas.';
const labScope = 'Solo se prueban copias temporales de una base SQLite sintética, sin datos del usuario. Si no se verifica el aislamiento del directorio temporal (Windows), se bloquean las pruebas en disco.';
const limits = 'Si faltan datos, la comprobación queda bloqueada. Las recomendaciones no confirman vulnerabilidades.';
const fileError = 'Selecciona un archivo JSON local de hasta 128 KiB.';
type Checks = NonNullable<Outcome['databaseChecks']>;

function download(name: string, data: unknown) {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' }));
  link.download = `aegislab-${name}.json`;
  link.click();
  window.setTimeout(() => URL.revokeObjectURL(link.href), 30000);
}

function template(engine: keyof typeof engines) {
  const integer = { type: 'integer', nullable: false, required: true };
  download(`database-${engine}`, {
    engine, foreignKeysEnabled: true, ...(engine !== 'sqlite' && { superuser: false, tls: true }),
    ...(engine === 'mysql' && { strictMode: true }),
    durable: true, backup: true, restoreTested: false, integrityOk: true, atomicWrites: true,
    schemaVersion: 1, migrationVersion: 1, fullScans: 0, lockWaits: 0,
    tables: [
      {
        columns: [integer, { type: 'text', nullable: false, required: true, sensitive: true, publicRead: false }],
        primaryKey: [0], unique: [[1]], indexes: [], foreignKeys: [],
      },
      {
        columns: [integer, integer, { type: 'date', nullable: true }],
        primaryKey: [0], unique: [], indexes: [[1]], foreignKeys: [{ columns: [1], target: 0, references: [0] }],
      },
    ],
  });
}

function Report({ job }: { job: Job }) {
  const t = useContext(Labels);
  const text = (s: string) => isLabel(s) ? t(s) : s;
  const [stopping, setStopping] = useState(false);
  const [error, setError] = useState(false);
  const result = job.results.find(r => r.engine === 'database');
  const checks = result?.databaseChecks ?? [];
  const groups = new Map<string, Checks>();
  for (const check of checks) {
    if (!groups.has(check.category)) groups.set(check.category, []);
    groups.get(check.category)?.push(check);
  }
  async function stop() {
    setStopping(true);
    setError(false);
    try { await cancelAudit(job.id); }
    catch { setError(true); setStopping(false); }
  }
  function exportReport() {
    download(`report-${job.id}`, {
      engine: job.plan.database?.engine, lab: job.plan.database?.lab, state: result?.state,
      scope: t(job.plan.database?.lab ? labScope : scope), notice: t(limits),
      databaseChecks: checks.map(({ category, name, status, evidence, recommendation }) =>
        ({ category, name, status, evidence, recommendation })),
    });
  }
  return <>
    <div className="flex flex-wrap gap-3 items-center justify-between">
      <strong role="status">{t(states[job.state])} · {job.progress}% · {job.elapsedMs} ms</strong>
      {(job.state === 'queued' || job.state === 'running') &&
        <button className="secondary error" disabled={stopping} onClick={() => void stop()}><X />{t(stopping ? 'Cancelando…' : 'Cancelar')}</button>}
      {!!checks.length && <button className="secondary" onClick={exportReport}><Download />{t('Descargar informe JSON')}</button>}
    </div>
    {error && <p className="error" role="alert">{t('No se pudo cancelar. Inténtalo de nuevo.')}</p>}
    {checks.length > 0 ? <>
      <p>{t(job.plan.database?.lab ? labScope : scope)} {t(limits)}</p>
      <p className="text-sm">{t('El informe no incluye el JSON de entrada, el nombre del proyecto ni su ruta.')}</p>
      {Array.from(groups, ([category, rows]) => <details className="notice web-check" key={category}>
        <summary>{text(category)} · {t('Superadas')}: {rows.filter(c => c.status === 'passed').length}
          {' · '}{t('Fallidas')}: {rows.filter(c => c.status === 'failed').length}
          {' · '}{t('Bloqueadas')}: {rows.filter(c => c.status === 'blocked').length}</summary>
        {rows.map((c, i) => <div key={i} className="api-field mt-3">
          <strong className={c.status === 'failed' ? 'error' : ''}>{text(c.name)} · {t(statuses[c.status])}</strong>
          <dl><dt>{t('Evidencia')}</dt><dd>{text(c.evidence)}</dd>
            <dt>{t('Recomendación')}</dt><dd>{text(c.recommendation)}</dd></dl>
        </div>)}
      </details>)}
    </> : <p>{t('No hay resultados para esta revisión.')}</p>}
  </>;
}

export function DatabaseLab({ projects, blocked, reports, navigate }: {
  projects: Project[]; blocked: boolean; reports: boolean;
  navigate: (page: 'Proyectos' | 'Auditorías activas' | 'Bases de datos') => void;
}) {
  const t = useContext(Labels);
  const [projectId, setProjectId] = useState(projects[0]?.id);
  const project = projects.find(p => p.id === projectId) ?? projects[0];
  const [lab, setLab] = useState(false);
  const [file, setFile] = useState<File>();
  const [pending, setPending] = useState(false);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [selected, setSelected] = useState('');
  const [error, setError] = useState<Label | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const history = useRef<HTMLElement>(null);
  const disabled = pending || blocked;
  const engine = plan?.engines.find(e => e.id === 'database' && !e.skip);
  useEffect(() => {
    if (plan || error) heading.current?.scrollIntoView({ block: 'start' });
  }, [plan, error]);
  async function prepare() {
    if (disabled || (!lab && !file)) return;
    setPending(true);
    setConfirmed(false);
    setError(null);
    try {
      const raw = lab ? null : await file!.text();
      if (!heading.current) return;
      const next = await planDatabase(project.id, raw, lab);
      if (next.projectId !== project.id || next.database?.lab !== lab || (lab && next.database.engine !== 'sqlite') ||
        next.engines.some(e => !e.skip && e.id !== 'database')) throw new Error();
      setPlan(next);
    } catch { setError('No se pudo preparar el plan. Revisa el proyecto y, si corresponde, el formato del JSON.'); }
    finally { setPending(false); }
  }
  async function approve() {
    if (!plan || !engine || disabled || !confirmed || error) return;
    setPending(true);
    try {
      setSelected(await approveAudit(plan.id));
      setPlan(null);
      setFile(undefined);
      setLab(false);
      window.requestAnimationFrame(() => history.current?.scrollIntoView());
    } catch { setError('No se pudo aprobar. Prepara un nuevo plan.'); }
    finally { setPending(false); }
  }
  function renderHistory(jobs: Job[]) {
    const list = jobs.filter(j => reports ? j.results.some(r => r.engine === 'database' && r.databaseChecks?.length)
      : j.plan.projectId === project.id);
    const job = list.find(j => j.id === selected) ?? list[0];
    if (!job) return <p>{t(reports ? 'No hay informes de bases de datos.' : 'Aquí aparecerán los planes que apruebes.')}</p>;
    return <>
      <label>{t('Revisión de bases de datos')}<select value={job.id} onChange={e => setSelected(e.target.value)}>
        {list.map(j => <option key={j.id} value={j.id}>
          {j.plan.project} · {j.plan.database?.lab ? t('Laboratorio SQLite') : engines[j.plan.database!.engine]} · {t(states[j.state])} · {j.id.slice(0, 8)}
        </option>)}
      </select></label>
      <Report key={job.id} job={job} />
    </>;
  }
  return <>
    <h1 ref={heading}>{t(reports ? 'Informes' : 'Bases de datos')}</h1>
    {reports && <p className="notice">{t('Solo se muestran informes de bases de datos.')}</p>}
    {error && <p role="alert" className="error">{t(error)}</p>}
    {!isTauri() ? <div className="empty panel"><Laptop /><h2>{t('Solo escritorio')}</h2></div> :
      !project ? <section className="empty panel"><Folder /><h2>{t('No hay proyectos registrados')}</h2>
        <button className="secondary mt-4" onClick={() => navigate('Proyectos')}>{t('Gestionar proyectos')}</button>
      </section> : plan?.database ? <section className="panel preferences">
        <h2 role="status">{t('Plan de auditoría')} · {t(lab ? 'Laboratorio SQLite' : 'Análisis estático de solo lectura')}</h2>
        <strong>{plan.project} · {engines[plan.database.engine]} · {t('Tablas')}: {plan.database.tables}</strong>
        <p className="font-mono">{plan.path}</p>
        <p className="notice">{t(lab ? labScope : scope)} {t(limits)}</p>
        {engine ? <>
          <p>CPU {engine.cpuPercent}% · {engine.memoryMb} MiB · {t('Tiempo máximo')}: {engine.timeoutMs} ms</p>
          <label className="flex gap-2"><input type="checkbox" disabled={disabled} checked={confirmed} onChange={e => setConfirmed(e.target.checked)} />
            {t(lab ? 'Autorizo las pruebas solo en copias sintéticas temporales.' : 'Autorizo solo el análisis estático de los metadatos.')}
          </label>
        </> : <p>{t('No hay motores compatibles. Cambia el perfil o revisa los límites de recursos.')}</p>}
        <div className="actions flex-wrap">
          <button className="secondary" disabled={pending} onClick={() => { setPlan(null); setFile(undefined); setError(null); }}>{t('Atrás')}</button>
          <button className="primary" disabled={disabled || !engine || !confirmed || !!error} onClick={() => void approve()}>{t(pending ? 'Aprobando…' : 'Aprobar e iniciar')}</button>
        </div>
      </section> : <>
        {!reports && <fieldset className="panel preferences min-w-0" disabled={pending}>
          <label>{t('Proyecto')}<select value={project.id} onChange={e => {
            setProjectId(Number(e.target.value)); setSelected(''); setFile(undefined); setLab(false); setError(null);
          }}>
            {projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select></label>
          <p className="font-mono text-sm">{project.path}</p>
          <div className="database-modes">
            {[false, true].map(mode => <label className="notice" key={String(mode)} data-selected={lab === mode}>
              <input type="radio" name="database-mode" checked={lab === mode} disabled={blocked}
                onChange={() => { setLab(mode); setFile(undefined); setError(null); }} />
              <span><strong>{t(mode ? 'Laboratorio SQLite' : 'Análisis estático de solo lectura')}</strong>
                <span className="block mt-1 font-normal">{t(mode ? labScope : scope)}</span></span>
            </label>)}
          </div>
          {!lab && <>
            <h3>{t('Plantillas JSON editables')}</h3>
            <div className="flex flex-wrap gap-2">
              {(['sqlite', 'postgresql', 'mysql'] as const).map(id => <button className="secondary" key={id}
                onClick={() => template(id)}><Download />{engines[id]}</button>)}
            </div>
            <p className="text-sm">{t('Adapta el ejemplo y omite los valores desconocidos. Usa de 1 a 32 tablas, hasta 32 elementos por lista e índices desde 0.')}</p>
            <label>{t('Metadatos JSON locales (máximo 128 KiB)')}
              <input key={project.id} type="file" accept=".json,application/json" disabled={blocked} onChange={e => {
                const next = e.target.files?.[0];
                if (next && (!/\.json$/i.test(next.name) || !next.size || next.size > 128 * 1024)) {
                  e.target.value = ''; setFile(undefined); setError(fileError);
                } else { setFile(next); setError(null); }
              }} />
            </label>
          </>}
          <p className="text-sm">{t(limits)} {t('Revisa el plan antes de aprobarlo. Prepararlo no inicia la auditoría.')}</p>
          <button className="primary justify-self-end" disabled={disabled || (!lab && !file)} onClick={() => void prepare()}>
            {t(pending ? 'Preparando…' : 'Preparar plan')}
          </button>
        </fieldset>}
        <section className="panel preferences" ref={history}>
          <div className="flex gap-2 flex-wrap justify-between items-center">
            <h2>{t(reports ? 'Bases de datos' : 'Historial')}</h2>
            <button className="secondary" onClick={() => navigate(reports ? 'Bases de datos' : 'Auditorías activas')}>
              {t(reports ? 'Preparar una revisión en Bases de datos' : 'Auditorías activas')}
            </button>
          </div>
          <Audits databaseHistory={renderHistory} />
        </section>
      </>}
  </>;
}
