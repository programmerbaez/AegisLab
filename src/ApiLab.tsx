import { useContext, useEffect, useRef, useState } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import { Download, Folder, Laptop, Plus } from 'lucide-react';
import { Audits, states } from './Audits';
import { approveAudit, importApiContract, planAudit, type ApiConfig, type Endpoint, type Job, type Outcome, type Plan, type Project } from './ipc';
import { isLabel, Labels, type Label } from './labels';

const methods = ['GET', 'HEAD', 'OPTIONS', 'POST', 'PUT', 'PATCH', 'DELETE', 'GRAPHQL', 'WEBSOCKET'];
const kinds = ['string', 'integer', 'number', 'boolean', 'object', 'array'];
const hasLimits = (kind: string) => ['string', 'integer', 'number'].includes(kind);
const incompleteWarning = 'Esquema incompleto. Si no había una respuesta 2xx, el estado 200 puede ser un valor de ejemplo.';
const initial: Endpoint = { path: '', method: 'GET', status: 200, auth: false, fields: [], array: false, incomplete: false };
const scope = 'Servidor de prueba en memoria con datos sintéticos. Sin tráfico de red, servicios reales ni scripts. No se prueba el proyecto.';
const privacy = 'Las rutas y los nombres de los campos se guardan en el historial SQLite. No incluyas secretos.';
const statuses = { passed: 'Superada', failed: 'Fallida', blocked: 'Bloqueada' } as const;
type Cases = NonNullable<Outcome['cases']>;
type Field = Endpoint['fields'][number];

function record(value: unknown, keys: string[]): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value) && Object.keys(value).every(key => keys.includes(key));
}
function validField(field: unknown): field is Field {
  if (!record(field, ['name', 'kind', 'required', 'nullable', 'min', 'max'])) return false;
  const { name, kind, required, nullable, min, max } = field;
  const limit = (n: unknown): n is number | null | undefined => n == null || (typeof n === 'number' && Number.isInteger(n) &&
    (kind === 'string' ? n >= 0 && n <= 1024 : n >= -2147483648 && n <= 2147483647));
  return typeof name === 'string' && /^[A-Za-z0-9_-]{1,48}$/.test(name) && typeof kind === 'string' && kinds.includes(kind) &&
    typeof required === 'boolean' && typeof nullable === 'boolean' &&
    (hasLimits(kind) ? limit(min) && limit(max) && (min == null || max == null || min <= max) : min == null && max == null);
}
function validPath(path: string) {
  return path === '/' || (path.length <= 160 && /^(\/[A-Za-z0-9_.{}:-]+)+$/.test(path) && !path.split('/').some(s => s === '.' || s === '..'));
}
function validEndpoint(value: unknown): value is Endpoint {
  if (!record(value, Object.keys(initial))) return false;
  const { path, method, status, auth, fields, array, incomplete } = value;
  return typeof path === 'string' && validPath(path) && typeof method === 'string' && methods.includes(method) &&
    typeof status === 'number' && Number.isInteger(status) && status >= 100 && status <= 599 &&
    typeof auth === 'boolean' && typeof array === 'boolean' && typeof incomplete === 'boolean' &&
    Array.isArray(fields) && fields.length <= 16 && fields.every(validField) && new Set(fields.map(f => f.name)).size === fields.length;
}
function validConfig(value: unknown): value is ApiConfig {
  if (!record(value, ['endpoints', 'fixture', 'only'])) return false;
  const { endpoints, fixture, only } = value;
  return (fixture === 'correct' || fixture === 'incorrect') && Array.isArray(endpoints) && endpoints.length > 0 && endpoints.length <= 16 &&
    endpoints.every(validEndpoint) && new Set(endpoints.map(e => `${e.method} ${e.path}`)).size === endpoints.length &&
    (only == null || (typeof only === 'string' && /^\d+:[a-z]+$/.test(only) && Number(only.split(':')[0]) < endpoints.length));
}

function ExportCases({ config }: { config: ApiConfig }) {
  const t = useContext(Labels);
  function download() {
    const link = document.createElement('a');
    link.href = URL.createObjectURL(new Blob([JSON.stringify(config, null, 2)], { type: 'application/json' }));
    link.download = 'aegislab-api.json';
    link.click();
    window.setTimeout(() => URL.revokeObjectURL(link.href), 30000);
  }
  return <button className="secondary" disabled={!validConfig(config)} onClick={download}><Download />{t('Exportar casos JSON')}</button>;
}

function RouteEditor({ endpoint, update, remove }: {
  endpoint: Endpoint; update: (change: Partial<Endpoint>) => void; remove?: () => void;
}) {
  const t = useContext(Labels);
  const { path, method, status, fields } = endpoint;
  const edit = (index: number, change: Partial<Field>) => update({ fields: fields.map((f, i) => i === index ? { ...f, ...change } : f) });
  return <div className="notice api-route grid gap-3">
    <div className="api-inputs">
      <label>{t('Método')}<select value={method} onChange={e => update({ method: e.target.value })}>
        {methods.map(m => <option key={m}>{m}</option>)}
      </select></label>
      <label>{t('Ruta')}<input className="font-mono" value={path} maxLength={160} placeholder="/productos" spellCheck={false}
        aria-invalid={!!path && !validPath(path)} onChange={e => update({ path: e.target.value })} /></label>
      <label>{t('Estado HTTP')}<input type="number" min={100} max={599} value={Number.isNaN(status) ? '' : status}
        onChange={e => update({ status: e.target.valueAsNumber })} /></label>
    </div>
    <div className="flex flex-wrap gap-4">
      <label className="flex gap-2"><input type="checkbox" checked={endpoint.auth} onChange={e => update({ auth: e.target.checked })} />{t('Sesión obligatoria')}</label>
      <label className="flex gap-2"><input type="checkbox" checked={endpoint.array} onChange={e => update({ array: e.target.checked })} />{t('Respuesta en lista')}</label>
    </div>
    {endpoint.incomplete && <strong role="status">{t(incompleteWarning)}</strong>}
    {fields.length > 0 && <p>{t('Campos únicos de hasta 48 caracteres: letras ASCII, números, _ o -. Límites enteros; para texto, de 0 a 1024.')}</p>}
    {fields.map((field, i) => <div className="api-field grid gap-2" key={i}>
      <div className="api-inputs">
        <label>{t('Campo')}<input value={field.name} maxLength={48} onChange={e => edit(i, { name: e.target.value })} /></label>
        <label>{t('Tipo')}<select value={field.kind} onChange={e => edit(i, { kind: e.target.value, min: null, max: null })}>
          {kinds.map(k => <option key={k}>{k}</option>)}
        </select></label>
        {hasLimits(field.kind) && (['min', 'max'] as const).map(key => <label key={key}>{t(key === 'min' ? 'Mínimo' : 'Máximo')}
          <input type="number" value={field[key] ?? ''} min={field.kind === 'string' ? 0 : -2147483648}
            max={field.kind === 'string' ? 1024 : 2147483647}
            onChange={e => edit(i, { [key]: e.target.value === '' ? null : e.target.valueAsNumber })} /></label>)}
      </div>
      <div className="flex flex-wrap gap-3 items-center">
        <label className="flex gap-2"><input type="checkbox" checked={field.required} onChange={e => edit(i, { required: e.target.checked })} />{t('Obligatorio')}</label>
        <label className="flex gap-2"><input type="checkbox" checked={field.nullable} onChange={e => edit(i, { nullable: e.target.checked })} />{t('Admite nulos')}</label>
        <button className="secondary ml-auto" onClick={() => update({ fields: fields.filter((_, j) => j !== i) })}>{t('Quitar campo')}</button>
      </div>
    </div>)}
    <div className="flex flex-wrap gap-2 justify-between">
      <button className="secondary" disabled={fields.length >= 16}
        onClick={() => update({ fields: [...fields, { name: '', kind: 'string', required: true, nullable: false }] })}>
        <Plus />{t('Campo de respuesta')} ({fields.length}/16)
      </button>
      {remove && <button className="secondary" onClick={remove}>{t('Quitar ruta')}</button>}
    </div>
  </div>;
}

function Results({ cases, repeat }: { cases: Cases; repeat?: (id: string) => void }) {
  const t = useContext(Labels);
  const text = (s: string) => isLabel(s) ? t(s) : s;
  const groups = new Map<string, Cases>();
  for (const item of cases) {
    const key = `${item.method} ${item.path} · ${text(item.category)}`;
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key)?.push(item);
  }
  return <>{Array.from(groups, ([key, rows]) => <details className="notice web-check" key={key}>
    <summary>{key} · {t('Fallidas')}: {rows.filter(c => c.status === 'failed').length}/{rows.length} · {t('Bloqueadas')}: {rows.filter(c => c.status === 'blocked').length}</summary>
    {rows.map(c => <div key={c.id} className="api-field mt-3">
      <strong>{text(c.name)} · {t(statuses[c.status])}</strong>
      <dl><dt>{t('Esperado')}</dt><dd>{text(c.expected)}</dd><dt>{t('Observado')}</dt><dd>{text(c.observed)}</dd></dl>
      <button className="secondary mt-3" disabled={!repeat} onClick={() => repeat?.(c.id)}>{t('Preparar repetición')}</button>
    </div>)}
  </details>)}</>;
}

export function ApiLab({ projects, blocked, navigate }: {
  projects: Project[]; blocked: boolean; navigate: (page: 'Proyectos' | 'Auditorías activas') => void;
}) {
  const t = useContext(Labels);
  const [projectId, setProjectId] = useState(projects[0]?.id);
  const project = projects.find(p => p.id === projectId) ?? projects[0];
  const [config, setConfig] = useState<ApiConfig>({ endpoints: [initial], fixture: 'correct' });
  const [selected, setSelected] = useState('');
  const [pending, setPending] = useState(false);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [error, setError] = useState<Label | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const history = useRef<HTMLElement>(null);
  const mounted = useRef(false);
  const { endpoints, fixture, only } = config;
  const disabled = pending || blocked;
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  useEffect(() => {
    if (plan || error) heading.current?.scrollIntoView({ block: 'start' });
  }, [plan, error]);
  async function load(file: File) {
    setPending(true);
    setError(null);
    try {
      if (file.size > 256 * 1024) throw new Error();
      const raw = await file.text();
      const json: unknown = JSON.parse(raw);
      const next = json && typeof json === 'object' && 'endpoints' in json ? json :
        { endpoints: await importApiContract(raw), fixture: 'correct' };
      if (!validConfig(next)) throw new Error();
      setConfig(next);
    } catch { setError('No se pudo importar. Comprueba el formato y los valores del JSON.'); }
    finally { setPending(false); }
  }
  async function prepare(api: ApiConfig) {
    if (disabled || !validConfig(api)) return;
    setPending(true);
    setConfirmed(false);
    setError(null);
    try {
      const next = await planAudit(project.id, 'custom', [], ['apiLab'], undefined, api);
      if (!next.api || next.engines.some(e => !e.skip && e.id !== 'apiLab')) throw new Error();
      setPlan(next);
    } catch { setError('No se pudo preparar el plan. Revisa el proyecto y las exclusiones.'); }
    finally { setPending(false); }
  }
  async function approve() {
    if (!plan || disabled || !confirmed || error) return;
    setPending(true);
    try {
      setSelected(await approveAudit(plan.id));
      setPlan(null);
      if (mounted.current) window.requestAnimationFrame(() => history.current?.scrollIntoView());
    } catch { setError('No se pudo aprobar. Prepara un nuevo plan.'); }
    finally { setPending(false); }
  }
  function renderHistory(jobs: Job[]) {
    const list = jobs.filter(j => j.plan.projectId === project.id);
    const job = list.find(j => j.id === selected) ?? list[0];
    const api = job?.plan.api;
    if (!api) return <p>{t('Aquí aparecerán los planes que apruebes.')}</p>;
    const cases = job.results.find(r => r.engine === 'apiLab')?.cases ?? [];
    return <>
      <label>{t('Simulación de API')}<select value={job.id} onChange={e => setSelected(e.target.value)}>
        {list.map(j => <option value={j.id} key={j.id}>{j.plan.project} · {t(states[j.state])} · {j.id.slice(0, 8)}</option>)}
      </select></label>
      <div className="flex gap-3 items-center flex-wrap justify-between">
        <p>{t('Escenario simulado')}: {t(api.fixture === 'correct' ? 'Correcto' : 'Incorrecto')} · {job.progress}%</p>
        <ExportCases config={api} />
      </div>
      <Results key={job.id} cases={cases} repeat={disabled ? undefined : id => void prepare({ ...api, only: id })} />
    </>;
  }
  const engine = plan?.engines.find(e => e.id === 'apiLab' && !e.skip);
  return <>
    <h1 ref={heading}>{t('API y comunicaciones')}</h1>
    <div className="notice"><strong>{t(scope)}</strong><p>{t(privacy)}</p></div>
    {error && <p role="alert" className="error">{t(error)}</p>}
    {!isTauri() ? <div className="empty panel"><Laptop /><h2>{t('Solo escritorio')}</h2></div> :
      !project ? <section className="empty panel"><Folder /><h2>{t('No hay proyectos registrados')}</h2>
        <button className="secondary mt-4" onClick={() => navigate('Proyectos')}>{t('Gestionar proyectos')}</button>
      </section> : plan?.api ? <section className="panel preferences">
        <h2 role="status">{t('Plan de auditoría')} · {t('Simulación de API')}</h2>
        <strong>{plan.project} · {t('Personalizada')} · {t(plan.api.fixture === 'correct' ? 'Correcto' : 'Incorrecto')}</strong>
        <p className="font-mono">{plan.path}</p>
        {plan.api.only && <strong>{t('Solo este caso')}: {plan.api.only}</strong>}
        {plan.api.endpoints.map((e, i) => <div key={i} className="notice">
          <strong>{i}: {e.method} {e.path} · HTTP {e.status}</strong>
          {e.auth && ` · ${t('Sesión obligatoria')}`}{e.array && ` · ${t('Respuesta en lista')}`}{e.incomplete && ` · ${t(incompleteWarning)}`}
          <p>{e.fields.map(f => `${f.name}: ${f.kind}`).join(', ')}</p>
        </div>)}
        {engine ? <>
          <p>CPU {engine.cpuPercent}% · {engine.memoryMb} MiB · {t('Tiempo máximo')}: {engine.timeoutMs} ms</p>
          <label className="flex gap-2"><input disabled={disabled} type="checkbox" checked={confirmed} onChange={e => setConfirmed(e.target.checked)} />
            {t('He revisado el plan y autorizo solo esta simulación de API en memoria.')}
          </label>
        </> : <p>{t('No hay motores compatibles. Cambia el perfil o revisa los límites de recursos.')}</p>}
        <div className="actions flex-wrap">
          <button className="secondary" disabled={pending} onClick={() => { setPlan(null); setError(null); }}>{t('Atrás')}</button>
          <button className="primary" disabled={disabled || !engine || !confirmed || !!error} onClick={() => void approve()}>{t(pending ? 'Aprobando…' : 'Aprobar e iniciar')}</button>
        </div>
      </section> : <>
        <fieldset className="panel preferences" disabled={disabled}>
          <div className="api-inputs">
            <label>{t('Proyecto')}<select value={project.id} onChange={e => { setProjectId(Number(e.target.value)); setSelected(''); setConfig({ endpoints: [initial], fixture: 'correct' }); }}>
              {projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
            </select></label>
            <label>{t('Escenario simulado')}<select value={fixture} onChange={e => setConfig({ ...config, fixture: e.target.value as ApiConfig['fixture'] })}>
              <option value="correct">{t('Correcto')}</option><option value="incorrect">{t('Incorrecto')}</option>
            </select></label>
          </div>
          <p className="text-sm font-mono">{project.path}</p>
          <label>{t('Importar JSON')}<input type="file" accept=".json,application/json" onChange={e => {
            const file = e.target.files?.[0];
            e.target.value = '';
            if (file) void load(file);
          }} /></label>
          <p className="text-sm">{t('OpenAPI 3, Swagger 2, Postman 2 o casos exportados. Máximo 256 KiB. La importación sustituye las rutas sin iniciar pruebas.')}</p>
          <h2>{t('Rutas y respuestas')} · {endpoints.length}/16</h2>
          <p className="text-sm">{t('Usa / o segmentos ASCII sin URL, consulta ni barra final. Hasta 160 caracteres. No repitas método y ruta. Estado: 100–599.')}</p>
          {only && <button className="secondary" onClick={() => setConfig({ endpoints, fixture })}>{t('Solo este caso')}: {only} · {t('Incluir todos')}</button>}
          {endpoints.map((endpoint, index) => <RouteEditor key={index} endpoint={endpoint}
            update={change => setConfig({ fixture, endpoints: endpoints.map((e, i) => i === index ? { ...e, ...change } : e) })}
            remove={endpoints.length === 1 ? undefined : () => setConfig({ fixture, endpoints: endpoints.filter((_, i) => i !== index) })} />)}
          <div className="flex flex-wrap gap-3 justify-between">
            <button className="secondary" disabled={endpoints.length >= 16} onClick={() => setConfig({ fixture, endpoints: [...endpoints, initial] })}><Plus />{t('Añadir ruta')}</button>
            <ExportCases config={config} />
            <button className="primary" disabled={!validConfig(config)} onClick={() => void prepare(config)}>{t(pending ? 'Preparando…' : 'Preparar plan')}</button>
          </div>
          <p className="text-sm">{t('El JSON contiene solo la configuración normalizada, sin el archivo original.')}</p>
        </fieldset>
        <section className="panel preferences" ref={history}>
          <div className="flex gap-2 flex-wrap justify-between items-center">
            <h2>{t('Historial')}</h2>
            <button className="secondary" onClick={() => navigate('Auditorías activas')}>{t('Auditorías activas')}</button>
          </div>
          <Audits apiHistory={renderHistory} />
        </section>
      </>}
  </>;
}
