import { useContext, useEffect, useRef, useState } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import { ClipboardList, Folder, Laptop, SlidersHorizontal, X } from 'lucide-react';
import { approveAudit, cancelAudit, listAudits, planAudit, reviewFinding, type Finding, type Job, type Outcome, type Plan, type Profile, type Project } from './ipc';
import { isLabel, Labels, type Label } from './labels';
import { AuthLab, AuthMatrix, authDefaults, authScope, validOrgs } from './AuthLab';

const profiles: Record<Profile, Label> = {
  quick: 'Rápida', full: 'Completa', deep: 'Profunda', performance: 'Rendimiento', custom: 'Personalizada',
};
export const states: Record<Job['state'], Label> = {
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
  reused: 'Archivos desde caché', findings: 'Observaciones',
  requests: 'Solicitudes simuladas', matched: 'Coincidencias sintéticas', passed: 'Superadas', failed: 'Fallidas', blocked: 'Bloqueadas',
};
const checkStates = { passed: 'Superada', failed: 'Fallida', blocked: 'Bloqueada' } as const;
const engineNames: Record<string, Label> = {
  inventory: 'Inventario del proyecto', quality: 'Calidad y mantenibilidad',
  secrets: 'Secretos en archivos', gitHistory: 'Secretos en el historial de Git',
  webLab: 'Regresión web sintética', authLab: 'Simulación de permisos y sesiones',
  apiLab: 'Simulación de API', database: 'Bases de datos',
  desktop: 'Seguridad de aplicaciones de escritorio',
};
const scope = 'Inventario, calidad y búsqueda de secretos en modo de lectura. No se ejecuta código ni se validan credenciales.';
const profileScope = 'Rápida solo incluye inventario. Completa y Profunda añaden calidad y búsqueda de secretos. El historial de Git solo se revisa si lo seleccionas en Personalizada.';
const gitScope = 'Solo se leen objetos sueltos de Git. Si hay objetos empaquetados, la revisión es parcial.';
const webScope = 'Simulación local en memoria. No prueba la aplicación ni el proyecto, no acepta URL y no usa la red. El servidor real está bloqueado porque no se ha verificado el aislamiento. TLS no se evalúa.';
const webLimits = 'Hasta 19 solicitudes internas en 2 segundos, una a la vez. Profundidad: 0. La comprobación de TLS queda bloqueada.';
const qualityLimits = 'Hasta 512 KiB por archivo, 32 MiB de lectura y 100 observaciones por revisión.';
const qualityScope = 'Reglas para Rust, Swift, PHP, JavaScript, TypeScript y Python. En PHP, una llamada a dd solo es un indicio de Laravel.';
const desktopScope = 'Análisis estático de solo lectura del proyecto local registrado y revalidado. No ejecuta binarios; .exe y .msi no son compatibles.';

function DesktopOnly() {
  const t = useContext(Labels);
  return <div className="empty panel"><Laptop /><h2>{t('Solo escritorio')}</h2><p>{t(scope)}</p></div>;
}

function PlanDetails({ plan, preview = false }: { plan: Plan; preview?: boolean }) {
  const t = useContext(Labels);
  const terms = new Map(Object.entries(engineNames).map(([id, label]) => [id, t(label)]));
  terms.set('local', t('Proyecto local')).set('exclusions', t('Exclusiones'));
  const describe = (values: string[]) => values.map(value => terms.get(value) ?? value).join(', ') || t('Ninguno');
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
    {!plan.database && plan.engines.some(engine => engine.id === 'inventory' && !engine.skip) &&
      <p>{t('El detector respeta .gitignore y aplica exclusiones automáticas. Recorre hasta 32 niveles, 50 000 entradas y 5 000 carpetas. Lee hasta 512 KiB por archivo y 32 MiB en total.')}</p>}
    {plan.engines.filter(engine => !plan.database || engine.id === 'database').map(engine => <div key={engine.id} className="notice">
      <strong>{terms.get(engine.id) ?? engine.id} v{engine.version} · {engine.skip ? t(skips[engine.skip]) : t('Incluido')}</strong>
      <p>CPU {engine.cpuPercent}% · {engine.memoryMb} MiB · {t('Tiempo máximo')}: {engine.timeoutMs} ms</p>
      <p>{t('Riesgo')}: {engine.risk === 'readOnly' ? t('Solo lectura') : engine.risk}
        {' · '}{engine.id === 'database' && plan.database ? t(plan.database.lab ? 'Laboratorio SQLite' : 'Análisis estático de solo lectura')
          : engine.id === 'authLab' ? t(authScope) : engine.id === 'webLab' ? t(webScope) : engine.id === 'quality' ? t(qualityScope)
          : engine.id === 'desktop' ? t(desktopScope)
          : `${t('Tecnologías')}: ${engine.technologies.includes('*') ? t('Todas') : engine.technologies.join(', ') || t('Todas')}`}</p>
      {engine.id === 'quality' && !engine.skip && <p>{t(qualityLimits)}</p>}
      {engine.id === 'webLab' && !engine.skip && <p>{t(webLimits)}</p>}
      {engine.id === 'authLab' && plan.auth && <AuthLab config={plan.auth} />}
      {engine.id === 'secrets' && !engine.skip && <p>{t('También se revisan el índice local de Git y los archivos .env no ignorados.')}</p>}
      {engine.id === 'gitHistory' && !engine.skip && <p>{t(gitScope)}</p>}
      <p>{t('Funciones')}: {describe(engine.capabilities)} · {t('Requisitos')}: {describe(engine.requirements)}
        {' · '}{t('Parámetros')}: {describe(engine.parameters)}</p>
    </div>)}
  </>;
}

export function NewAudit({ projects, exclusions, navigate, busy, blocked, edit, startFull }: {
  startFull: boolean;
  projects: Project[]; exclusions: Record<number, string[]>; busy: boolean; blocked: boolean;
  navigate: (page: 'Proyectos' | 'Auditorías activas' | 'API y comunicaciones' | 'Bases de datos') => void;
  edit: (project: Project, source: HTMLElement) => void;
}) {
  const t = useContext(Labels);
  const [projectId, setProjectId] = useState(projects[0]?.id);
  const [profile, setProfile] = useState<Profile>(startFull ? 'full' : 'quick');
  const [engines, setEngines] = useState<string[]>([]);
  const [auth, setAuth] = useState(authDefaults);
  const includeAuth = profile === 'custom' && engines.includes('authLab');
  const invalidAuth = includeAuth && !validOrgs(auth);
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
  function clearOptIns() {
    setEngines(current => current.filter(id => id !== 'gitHistory' && id !== 'webLab' && id !== 'authLab'));
    setAuth(authDefaults);
    setConfirmed(false);
  }
  async function prepare() {
    if (blocked || pending || invalidAuth) return;
    setPending(true);
    setConfirmed(false);
    setError(null);
    try {
      setPlan(await planAudit(projectId, profile, patterns, profile === 'custom' ? engines : [], includeAuth ? auth : undefined));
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
          {t(plan.engines.some(engine => (engine.id === 'webLab' || engine.id === 'authLab') && !engine.skip)
            ? 'He revisado el plan y autorizo las tareas incluidas, también la simulación local.'
            : 'He revisado el plan y autorizo la lectura de estos archivos.')}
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
          <select disabled={pending} value={projectId} onChange={e => {
            setProjectId(Number(e.target.value));
            clearOptIns();
          }}>
            {projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
        </label>
        <p className="font-mono text-sm">{project.path}</p>
        <button className="secondary justify-self-start" disabled={busy || pending} onClick={e => edit(project, e.currentTarget)}>
          <SlidersHorizontal />{t('Exclusiones')} ({patterns.length})
        </button>
        {patterns.length > 0 && <div className="evidence">{patterns.join('\n')}</div>}
        <label>{t('Perfil')}
          <select disabled={pending} value={profile} onChange={e => {
            setProfile(e.target.value as Profile);
            clearOptIns();
          }}>
            {Object.entries(profiles).map(([id, label]) => <option key={id} value={id}>{t(label)}</option>)}
          </select>
        </label>
        <p>{t(profileScope)}</p>
        {profile === 'custom' && <>
          {Object.entries(engineNames).filter(([id]) => id !== 'apiLab' && id !== 'database').map(([id, label]) => <div key={id}>
            <label className="flex gap-2">
              <input type="checkbox" disabled={pending} checked={engines.includes(id)}
                aria-describedby={id === 'webLab' || id === 'gitHistory' || id === 'authLab' || id === 'desktop' ? `${id}-scope` : undefined}
                onChange={e => setEngines(e.target.checked ? [...engines, id] : engines.filter(item => item !== id))} />
              {t(label)} ({id})
            </label>
            {(id === 'webLab' || id === 'gitHistory') &&
              <p id={`${id}-scope`} className="mt-1 text-sm">{id === 'webLab' ? `${t(webScope)} ${t(webLimits)}` : t(gitScope)}</p>}
            {id === 'authLab' && <>
              <p id="authLab-scope" className="mt-1 text-sm">{t(authScope)}</p>
              {includeAuth && <fieldset disabled={pending} className="notice mt-3 min-w-0">
                <AuthLab config={auth} onChange={setAuth} />
              </fieldset>}
            </>}
            {id === 'desktop' && <p id="desktop-scope" className="mt-1 text-sm">{t(desktopScope)}</p>}
          </div>)}
          <button className="secondary justify-self-start" disabled={pending} onClick={() => navigate('API y comunicaciones')}>
            {t('Preparar una simulación en API y comunicaciones')}
          </button>
          <button className="secondary justify-self-start" disabled={pending} onClick={() => navigate('Bases de datos')}>
            {t('Preparar una revisión en Bases de datos')}
          </button>
        </>}
        <p>{t('Revisa el plan antes de aprobarlo. Prepararlo no inicia la auditoría.')}</p>
        {error && <p className="error" role="alert">{t(error)}</p>}
        <button className="primary justify-self-end" disabled={blocked || pending || invalidAuth || (profile === 'custom' && !engines.length)}
          onClick={() => void prepare()}>{t(pending ? 'Preparando…' : 'Preparar plan')}</button>
      </section>}
    </>}
  </>;
}

function ResultSummary({ result }: { result: Outcome }) {
  const t = useContext(Labels);
  const text = (value: string) => isLabel(value) ? t(value) : value;
  const webLab = result.engine === 'webLab';
  const authLab = result.engine === 'authLab';
  const state = (webLab || authLab) && result.state === 'completed' &&
    (result.metrics.blocked > 0 || result.checks?.some(check => check.status === 'blocked')) ? 'partial' : result.state;
  const reason = result.state === 'skipped' && Object.entries(skips).find(([code]) => code === result.error)?.[1];
  return <>
    <h3>{engineNames[result.engine] ? t(engineNames[result.engine]) : result.engine} · {t(states[state])} · {result.elapsedMs} ms</h3>
    {webLab && state !== 'skipped' && <p>{t(webScope)} {t(webLimits)}</p>}
    {authLab && state !== 'skipped' && <p>{t(authScope)}</p>}
    {result.engine === 'apiLab' && state !== 'skipped' && <p>{t('Consulta los casos en API y comunicaciones.')}</p>}
    {result.engine === 'database' && state !== 'skipped' && <p>{t('Consulta los resultados en Bases de datos o en Informes.')}</p>}
    {result.engine === 'gitHistory' && result.state !== 'skipped' && <p>{t(gitScope)}</p>}
    {reason && <p>{t(reason)}</p>}
    {result.state === 'failed' && <p className="error">{t('No se pudo completar el análisis.')}</p>}
    {!!result.metrics.limited && <p className="notice">{t('Resultados parciales. Se alcanzó un límite o se omitieron archivos.')}</p>}
    {result.metrics.files === 0 && <p className="notice">{t('No se incluyeron archivos en esta revisión.')}</p>}
    {Object.keys(result.metrics).some(key => metrics[key]) && <dl className="metrics">
      {Object.entries(result.metrics).map(([key, value]) => metrics[key] &&
        <div key={key}><dt>{t(result.engine === 'desktop' && key === 'files' ? 'Archivos candidatos' : metrics[key])}</dt><dd>{value}</dd></div>)}
    </dl>}
    {authLab && !!result.matrix?.length && <AuthMatrix rows={result.matrix} />}
    {(webLab || authLab) && !!result.checks?.length && <div className="grid gap-2">
      {authLab && <h3>{t('Comprobaciones de sesión')}</h3>}
      {result.checks.map((check, index) => <details className="notice web-check" key={`${check.name}-${index}`}>
        <summary>{text(check.name)} · {t(checkStates[check.status])}</summary>
        <dl>
          <dt>{t('Esperado')}</dt><dd>{text(check.expected)}</dd>
          <dt>{t('Observado')}</dt><dd>{text(check.observed)}</dd>
          <dt>{t('Evidencia')}</dt><dd className="whitespace-pre-wrap">{text(check.evidence)}</dd>
          <dt>{t('Confianza')}</dt><dd>{text(check.confidence)}</dd>
          <dt>{t('Referencia')}</dt><dd>{text(check.reference)}</dd>
        </dl>
      </details>)}
    </div>}
  </>;
}

const levels: Record<string, Label> = { low: 'Baja', medium: 'Media', high: 'Alta', info: 'Informativa' };

function SourceHistory({ jobs, initialJob }: { jobs: Job[]; initialJob?: string }) {
  const t = useContext(Labels);
  const [selected, setSelected] = useState(initialJob);
  const history = jobs.filter(job => job.plan.engines.some(engine => engine.id === 'quality' && !engine.skip));
  const job = history.find(item => item.id === selected) ?? history[0];
  const result = job?.results.find(item => item.engine === 'quality');
  const level = (value: string) => levels[value.toLowerCase()] ? t(levels[value.toLowerCase()]) : value;
  const text = (value: string) => isLabel(value) ? t(value) : value;
  return <>
    <div className="notice">
      <strong>{t('Calidad y mantenibilidad')}</strong>
      <p>{t('Solo se revisa la calidad del código. No se buscan vulnerabilidades ni se muestra el código original.')}</p>
      <p>{t(qualityScope)} {t(qualityLimits)}</p>
      <p>{t(profileScope)}</p>
    </div>
    {!job ? <div className="empty panel">
      <ClipboardList /><h2>{t('Sin revisiones de calidad')}</h2>
      <p>{t('Elige «Nueva auditoría» para preparar una revisión completa.')}</p>
    </div> : <section className="panel preferences">
      <label>{t('Historial')}
        <select value={job.id} onChange={e => setSelected(e.target.value)}>
          {history.map(item => <option key={item.id} value={item.id}>
            {item.plan.project} · {t(profiles[item.plan.profile])} · {t(states[item.state])} · {item.id.slice(0, 8)}
          </option>)}
        </select>
      </label>
      <p className="evidence">{job.plan.path}</p>
      {!result ? <p role="status">{t(states[job.state])} · {t('Sin resultados de calidad para este trabajo.')}</p> : <>
        <ResultSummary result={result} />
        {result.findings?.length ? <>
          <p>{t('Un hecho indica que se encontró un marcador de tarea. Las heurísticas señalan posibles problemas que debes revisar.')}</p>
          {result.findings.map((finding, index) => <details className="notice" key={`${job.id}-${index}`}>
            <summary>{t(finding.confirmed ? 'Hecho' : 'Heurística')} · {text(finding.description)} · {finding.file}:{finding.line}</summary>
            <div className="grid gap-2 mt-3">
              <p>{finding.id} · {t('Gravedad')}: {level(finding.severity)} · {t('Confianza')}: {level(finding.confidence)}</p>
              {!!finding.technologies.length && <p>{t('Tecnologías')}: {finding.technologies.map(text).join(', ')}</p>}
              {finding.cwe != null && <p>CWE: {finding.cwe}</p>}
              <p><strong>{t('Evidencia')}:</strong> {text(finding.evidence)}</p>
              <p><strong>{t('Causa')}:</strong> {text(finding.cause)}</p>
              <p><strong>{t('Recomendación')}:</strong> {text(finding.recommendation)}</p>
            </div>
          </details>)}
        </> : result.metrics.files > 0 && result.metrics.findings === 0 &&
          <p>{t('Sin observaciones en los archivos revisados.')}</p>}
      </>}
    </section>}
  </>;
}

type Review = NonNullable<Finding['review']>;
const reasons: Record<Review, Label> = {
  falsePositive: 'Falso positivo', synthetic: 'Dato sintético', acceptedRisk: 'Riesgo aceptado',
};
const secretConfidence: Record<string, Label> = {
  low: 'Baja (ejemplo)', medium: 'Media (probable)', high: 'Alta (sin validación)',
};

function SecretResults({ job, result, onReviewed }: { job: Job; result: Outcome; onReviewed: (job: Job) => void }) {
  const t = useContext(Labels);
  const text = (value: string) => isLabel(value) ? t(value) : value;
  const [showExcluded, setShowExcluded] = useState(false);
  const [pending, setPending] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  async function classify(id: string, review: Review | null) {
    setPending(id);
    setError(null);
    try { onReviewed(await reviewFinding(job.id, result.engine, id, review)); }
    catch { setError(id); }
    finally { setPending(null); }
  }
  if (!result.findings?.length) return result.state === 'completed' && result.metrics.files !== 0
    ? <p>{t('No se detectaron secretos en el contenido revisado.')}</p> : null;
  const active = result.findings.filter(finding => !finding.review);
  const excluded = result.findings.length - active.length;
  return <div className="grid gap-2 mt-3">
    <div className="flex flex-wrap items-center gap-3">
      <strong aria-live="polite">{t('Hallazgos activos')}: {active.length}</strong>
      <label className="flex gap-2">
        <input type="checkbox" checked={showExcluded} disabled={!excluded && !showExcluded}
          onChange={e => setShowExcluded(e.target.checked)} />
        {t('Mostrar excluidos')} ({excluded})
      </label>
    </div>
    {(showExcluded ? result.findings : active).map(finding => <details className="notice" key={finding.id}>
      <summary>{text(finding.description)} · {finding.file}:{finding.line}
        {finding.review && ` · ${t(reasons[finding.review])}`}</summary>
      <div className="grid gap-2 mt-3">
        <p className="evidence">{finding.id}</p>
        <p>{t('Gravedad')}: {levels[finding.severity] ? t(levels[finding.severity]) : finding.severity}
          {' · '}{t('Confianza')}: {secretConfidence[finding.confidence] ? t(secretConfidence[finding.confidence]) : finding.confidence}</p>
        <p><strong>{t('Evidencia enmascarada')}:</strong> <code className="evidence">{text(finding.evidence)}</code></p>
        <p><strong>{t('Causa')}:</strong> {text(finding.cause)}</p>
        <p><strong>{t('Recomendación')}:</strong> {text(finding.recommendation)}</p>
        <label>{t('Motivo de exclusión')}
          <select value={finding.review ?? ''} disabled={pending !== null || ['queued', 'running', 'cancelling'].includes(job.state)}
            onChange={e => void classify(finding.id, (e.target.value as Review) || null)}>
            <option value="">{t(finding.review ? 'Restaurar hallazgo' : 'Sin excluir')}</option>
            {Object.entries(reasons).map(([value, label]) => <option key={value} value={value}>{t(label)}</option>)}
          </select>
        </label>
        {pending === finding.id && <p role="status">{t('Guardando clasificación…')}</p>}
        {error === finding.id && <p role="alert" className="error">{t('No se pudo guardar la clasificación. Inténtalo de nuevo.')}</p>}
      </div>
    </details>)}
  </div>;
}

function AuditCard({ job, openSource, onReviewed }: { job: Job; openSource?: (id: string) => void; onReviewed: (job: Job) => void }) {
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
      <ResultSummary result={result} />
      {(result.engine === 'secrets' || result.engine === 'gitHistory') &&
        <SecretResults job={job} result={result} onReviewed={onReviewed} />}
      {result.engine === 'desktop' && !!result.findings?.length && <div className="grid gap-2 mt-3">
        <p>{t('Heurística')} · {t('Un hecho indica que se encontró un marcador de tarea. Las heurísticas señalan posibles problemas que debes revisar.')}</p>
        {result.findings.map(finding => <details className="notice" key={finding.id}>
          <summary>{t('Heurística')} · {finding.description} · {finding.file}:{finding.line}</summary>
          <dl>
            <dt>{t('Gravedad')}</dt><dd>{levels[finding.severity] ? t(levels[finding.severity]) : finding.severity}</dd>
            <dt>{t('Confianza')}</dt><dd>{levels[finding.confidence] ? t(levels[finding.confidence]) : finding.confidence}</dd>
            <dt>{t('Evidencia')}</dt><dd>{finding.evidence}</dd>
            <dt>{t('Causa')}</dt><dd>{finding.cause}</dd>
            <dt>{t('Recomendación')}</dt><dd>{finding.recommendation}</dd>
          </dl>
        </details>)}
      </div>}
      {result.engine === 'desktop' && result.metrics.files > 0 && !result.findings?.length &&
        ((result.state === 'partial' && result.metrics.limited > 0) ||
          (result.state === 'completed' && result.metrics.limited === 0)) && <p className="notice">
          {result.state === 'partial'
            ? t('Resultados parciales. Se alcanzó un límite o se omitieron archivos.')
            : t('Sin observaciones en los archivos revisados.')}
        </p>}
      {result.engine === 'quality' && result.state !== 'skipped' && openSource &&
        <button className="secondary" onClick={() => openSource(job.id)}>{t('Ver revisión de calidad')}</button>}
    </div>)}
    <details><summary>{t('Plan de auditoría')}</summary>
      <div className="grid gap-3 mt-3"><PlanDetails plan={job.plan} /></div>
    </details>
  </article>;
}

export function Audits({ compact = false, source = false, initialJob, openSource, apiHistory, databaseHistory }: {
  apiHistory?: (jobs: Job[]) => React.ReactNode;
  databaseHistory?: (jobs: Job[]) => React.ReactNode;
  compact?: boolean; source?: boolean; initialJob?: string; openSource?: (id: string) => void;
}) {
  const t = useContext(Labels);
  const [jobs, setJobs] = useState<Job[] | null>(null);
  const [error, setError] = useState(false);
  const revision = useRef(0);
  function reviewed(updated: Job) {
    revision.current++;
    setJobs(current => current && current.map(job => job.id === updated.id ? updated : job));
  }
  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    let timer: number;
    async function refresh() {
      const before = revision.current;
      try {
        const latest = await listAudits();
        if (!disposed && before === revision.current) { setJobs(latest); setError(false); }
      } catch { if (!disposed) setError(true); }
      if (!disposed) timer = window.setTimeout(refresh, compact ? 4000 : 1000);
    }
    void refresh();
    return () => { disposed = true; window.clearTimeout(timer); };
  }, [compact]);
  if (!isTauri()) return compact ? <div className="empty"><Laptop />{t('Solo escritorio')}</div> : <DesktopOnly />;
  if (error) return <p className="error p-4" role="alert">{t('No se pudieron actualizar las auditorías. Reintentando…')}</p>;
  if (!jobs) return <p className="p-4" role="status">{t('Cargando…')}</p>;
  if (apiHistory) return apiHistory(jobs.filter(job => job.plan.api));
  if (databaseHistory) return databaseHistory(jobs.filter(job => job.plan.database));
  if (source) return <SourceHistory jobs={jobs} initialJob={initialJob} />;
  if (!jobs.length) return <div className={compact ? 'empty' : 'empty panel'}>
    <ClipboardList /><h3>{t('Sin auditorías para mostrar')}</h3>
    <p>{t('Aquí aparecerán los planes que apruebes.')}</p>
  </div>;
  if (compact) return <ul>{jobs.slice(0, 3).map(job => <li className="row flex-wrap" key={job.id}>
    <strong>{job.plan.project}</strong><span className="ml-auto">{t(states[job.state])} · {job.progress}%</span>
  </li>)}</ul>;
  return <>
    {jobs.every(job => !job.plan.database) && <p className="notice">{t(scope)}</p>}
    <h2>{t('En curso y recientes')}</h2>
    {jobs.map(job => <AuditCard key={job.id} job={job} openSource={openSource} onReviewed={reviewed} />)}
  </>;
}
