import { useContext, useEffect, useRef, useState } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import { ClipboardList, Folder, Laptop, SlidersHorizontal, X } from 'lucide-react';
import { approveAudit, cancelAudit, listAudits, planAudit, type Job, type Plan, type Profile, type Project } from './ipc';
import { Labels, type Label } from './labels';

const profiles: Record<Profile, Label> = {
  quick: 'Rápida', full: 'Completa', deep: 'Profunda', performance: 'Rendimiento', custom: 'Personalizada',
};
const states: Record<Job['state'], Label> = {
  queued: 'En cola', running: 'En curso', cancelling: 'Cancelando…', cancelled: 'Cancelada',
  completed: 'Finalizada', partial: 'Parcial', failed: 'Fallida', timedOut: 'Tiempo agotado',
  skipped: 'Omitida', interrupted: 'Interrumpida',
};
const skips = {
  profile: 'Fuera del perfil', resources: 'Recursos insuficientes', requirements: 'Requisitos no cumplidos',
  risk: 'Riesgo no permitido', technology: 'Tecnología incompatible',
} as const;
const metrics: Record<string, Label> = {
  files: 'Archivos incluidos', relevantFiles: 'Archivos relevantes', bytes: 'Bytes incluidos',
  languages: 'Lenguajes', skipped: 'Incidencias u omisiones',
};
const scope = 'Solo inventario estático de archivos locales en modo de lectura. No se ejecuta código ni se realizan pruebas de seguridad.';

function DesktopOnly() {
  const t = useContext(Labels);
  return <div className="empty panel"><Laptop /><h2>{t('Solo escritorio')}</h2><p>{t(scope)}</p></div>;
}

function PlanDetails({ plan, preview = false }: { plan: Plan; preview?: boolean }) {
  const t = useContext(Labels);
  const terms = new Map([['inventory', t('Inventario del proyecto')], ['local', t('Proyecto local')], ['exclusions', t('Exclusiones')]]);
  const describe = (values: string[]) => values.map(value => terms.get(value) ?? value).join(', ');
  return <>
    <div className="project-name">
      <h3>{plan.project} · {t(profiles[plan.profile])}</h3>
      <p className="font-mono">{plan.path}</p>
    </div>
    <div>{t('Máximo de auditorías simultáneas')}: {plan.concurrency}
      {preview ? <>
        <p>{t('Exclusiones de sesión')}: {plan.exclusions.length}</p>
        <div className="evidence">{plan.exclusions.join('\n')}</div>
      </> : <p>{t('Por privacidad, no se guardan los patrones de exclusión de la sesión.')}</p>}
    </div>
    <p>{t('El detector respeta .gitignore y aplica exclusiones automáticas. Recorre hasta 32 niveles, 50 000 entradas y 5 000 carpetas. Lee hasta 512 KiB por archivo y 32 MiB en total.')}</p>
    {plan.engines.map(engine => <div key={engine.id} className="notice">
      <strong>{engine.id} v{engine.version} · {engine.skip ? t(skips[engine.skip]) : t('Incluido')}</strong>
      <p>CPU {engine.cpuPercent}% · {engine.memoryMb} MiB · {t('Tiempo máximo')}: {engine.timeoutMs} ms</p>
      <p>{t('Riesgo')}: {engine.risk === 'readOnly' ? t('Solo lectura') : engine.risk}
        {' · '}{t('Tecnologías')}: {engine.technologies.includes('*') ? t('Todas') : engine.technologies.join(', ') || t('Todas')}</p>
      <p>{t('Funciones')}: {describe(engine.capabilities)} · {t('Requisitos')}: {describe(engine.requirements)}
        {' · '}{t('Parámetros')}: {describe(engine.parameters)}</p>
    </div>)}
  </>;
}

export function NewAudit({ projects, exclusions, navigate, busy, blocked, edit }: {
  projects: Project[]; exclusions: Record<number, string[]>; busy: boolean; blocked: boolean;
  navigate: (page: 'Proyectos' | 'Auditorías activas') => void;
  edit: (project: Project, source: HTMLElement) => void;
}) {
  const t = useContext(Labels);
  const [projectId, setProjectId] = useState(projects[0]?.id);
  const [profile, setProfile] = useState<Profile>('quick');
  const [inventory, setInventory] = useState(false);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<Label | null>(null);
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  const project = projects.find(p => p.id === projectId);
  const patterns = exclusions[projectId] ?? [];
  const eligible = plan?.engines.some(engine => engine.skip === null);
  async function prepare() {
    if (blocked || pending) return;
    setPending(true);
    setConfirmed(false);
    setError(null);
    try {
      setPlan(await planAudit(projectId, profile, patterns, profile === 'custom' && inventory ? ['inventory'] : []));
    } catch { setError('No se pudo preparar el plan. Revisa el proyecto y las exclusiones.'); }
    finally { setPending(false); }
  }
  async function approve() {
    if (blocked || !plan || !eligible || !confirmed || pending) return;
    setPending(true);
    try {
      await approveAudit(plan.id);
      if (mounted.current) navigate('Auditorías activas');
    } catch {
      setError('No se pudo aprobar. Prepara un nuevo plan.');
      setPending(false);
    }
  }
  return <>
    <h1>{t('Nueva auditoría')}</h1>
    {!isTauri() ? <DesktopOnly /> : !project ? <section className="empty panel">
      <Folder /><h2>{t('No hay proyectos registrados')}</h2><p>{t('Registra un proyecto local para verlo aquí.')}</p>
      <button className="secondary mt-4" onClick={() => navigate('Proyectos')}>{t('Gestionar proyectos')}</button>
    </section> : <>
      <p className="notice">{t(scope)}</p>
      {plan ? <section className="panel preferences">
        <h2 role="status">{t('Plan de auditoría')}</h2>
        <PlanDetails plan={plan} preview />
        {eligible ? <label className="flex gap-2 items-start">
          <input type="checkbox" checked={confirmed} disabled={pending} onChange={e => setConfirmed(e.target.checked)} />
          {t('He revisado el plan y autorizo la lectura de estos archivos.')}
        </label> : <p role="status">{t('No hay motores compatibles. Cambia el perfil o revisa los límites de recursos.')}</p>}
        {error && <p className="error" role="alert">{t(error)}</p>}
        <div className="actions flex-wrap">
          <button className="secondary" disabled={pending} onClick={() => { setPlan(null); setError(null); }}>{t('Atrás')}</button>
          <button className="primary" disabled={blocked || pending || !eligible || !confirmed || !!error} onClick={() => void approve()}>
            {t(pending ? 'Aprobando…' : 'Aprobar e iniciar')}
          </button>
        </div>
      </section> : <section className="panel preferences">
        <label>{t('Proyecto')}
          <select disabled={pending} value={projectId} onChange={e => setProjectId(Number(e.target.value))}>
            {projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
        </label>
        <p className="font-mono text-sm">{project.path}</p>
        <button className="secondary justify-self-start" disabled={busy || pending} onClick={e => edit(project, e.currentTarget)}>
          <SlidersHorizontal />{t('Exclusiones')} ({patterns.length})
        </button>
        {patterns.length > 0 && <div className="evidence">{patterns.join('\n')}</div>}
        <label>{t('Perfil')}
          <select disabled={pending} value={profile} onChange={e => setProfile(e.target.value as Profile)}>
            {Object.entries(profiles).map(([id, label]) => <option key={id} value={id}>{t(label)}</option>)}
          </select>
        </label>
        {profile === 'custom' && <label className="flex gap-2">
          <input type="checkbox" disabled={pending} checked={inventory} onChange={e => setInventory(e.target.checked)} />
          {t('Inventario del proyecto')} (inventory)
        </label>}
        <p>{t('Revisa el plan antes de aprobarlo. Prepararlo no inicia la auditoría.')}</p>
        {error && <p className="error" role="alert">{t(error)}</p>}
        <button className="primary justify-self-end" disabled={blocked || pending || (profile === 'custom' && !inventory)}
          onClick={() => void prepare()}>{t(pending ? 'Preparando…' : 'Preparar plan')}</button>
      </section>}
    </>}
  </>;
}

function AuditCard({ job }: { job: Job }) {
  const t = useContext(Labels);
  const [stopping, setStopping] = useState(false);
  const [error, setError] = useState(false);
  async function stop() {
    setStopping(true);
    setError(false);
    try { await cancelAudit(job.id); }
    catch { setError(true); setStopping(false); }
  }
  return <article className="panel preferences">
    <div className="flex items-center flex-wrap gap-3 justify-between">
      <h2>{job.plan.project} · {t(profiles[job.plan.profile])}</h2>
      {(job.state === 'queued' || job.state === 'running') &&
        <button className="secondary error" disabled={stopping} onClick={() => void stop()}>
          <X />{t(stopping ? 'Cancelando…' : 'Cancelar')}
        </button>}
    </div>
    {error && <p className="error" role="alert">{t('No se pudo cancelar. Inténtalo de nuevo.')}</p>}
    <div><strong>{t(states[job.state])}</strong> · {job.progress}% · {job.elapsedMs} ms</div>
    <progress className="w-full" value={job.progress} max={100} aria-label={job.plan.project} />
    {job.results.map(result => <div key={result.engine}>
      <h3>{result.engine} · {t(states[result.state])} · {result.elapsedMs} ms</h3>
      <p>{t('Sin pruebas de seguridad')} · {t('Pruebas superadas')}: {result.passed}</p>
      {result.error && <p className="error">{t('No se pudo completar el inventario. Revisa la ruta, los permisos de lectura y las exclusiones.')}</p>}
      {!!result.metrics.limited && <p>{t('Resultados parciales. Se alcanzó un límite o no se pudieron aplicar todas las exclusiones.')}</p>}
      <dl className="metrics">
        {Object.entries(result.metrics).map(([key, value]) => metrics[key] &&
          <div key={key}><dt>{t(metrics[key])}</dt><dd>{value}</dd></div>)}
      </dl>
    </div>)}
    <details><summary>{t('Plan de auditoría')}</summary>
      <div className="grid gap-3 mt-3"><PlanDetails plan={job.plan} /></div>
    </details>
  </article>;
}

export function Audits({ compact = false }: { compact?: boolean }) {
  const t = useContext(Labels);
  const [jobs, setJobs] = useState<Job[] | null>(null);
  const [error, setError] = useState(false);
  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    let timer: number;
    async function refresh() {
      try {
        const latest = await listAudits();
        if (!disposed) { setJobs(latest); setError(false); }
      } catch { if (!disposed) setError(true); }
      if (!disposed) timer = window.setTimeout(refresh, compact ? 4000 : 1000);
    }
    void refresh();
    return () => { disposed = true; window.clearTimeout(timer); };
  }, [compact]);
  if (!isTauri()) return compact ? <div className="empty"><Laptop />{t('Solo escritorio')}</div> : <DesktopOnly />;
  if (error) return <p className="error p-4" role="alert">{t('No se pudieron actualizar las auditorías. Reintentando…')}</p>;
  if (!jobs) return <p className="p-4" role="status">{t('Cargando…')}</p>;
  if (!jobs.length) return <div className={compact ? 'empty' : 'empty panel'}>
    <ClipboardList /><h3>{t('Sin auditorías para mostrar')}</h3>
    <p>{t('Aquí aparecerán los planes que apruebes.')}</p>
  </div>;
  if (compact) return <ul>{jobs.slice(0, 3).map(job => <li className="row flex-wrap" key={job.id}>
    <strong>{job.plan.project}</strong><span className="ml-auto">{t(states[job.state])} · {job.progress}%</span>
  </li>)}</ul>;
  return <>
    <p className="notice">{t(scope)}</p>
    <h2>{t('En curso y recientes')}</h2>
    {jobs.map(job => <AuditCard key={job.id} job={job} />)}
  </>;
}
