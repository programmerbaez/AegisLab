import { useContext, useLayoutEffect, useRef, useState } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import { Boxes, Download, Folder, Laptop, RefreshCw, ScanLine } from 'lucide-react';
import { dependencySbom, scanDependencies, type Component, type Project, type ScaReport } from './ipc';
import { Labels, type Label } from './labels';

const local = 'El análisis local solo lee archivos del proyecto y datos en caché. No envía información.';
const disclosure = 'Para consultar avisos y registros públicos, se enviarán a OSV y a los registros el ecosistema y el nombre de cada paquete consultado. En Swift, el nombre incluye la URL del repositorio de GitHub. Estos datos pueden ser privados. GitHub y NVD podrán recibir identificadores públicos de avisos. No se enviarán versiones ni código fuente.';
const progress = {
  offline: 'Analizando dependencias…', online: 'Actualizando datos públicos…', download: 'Preparando SBOM…',
} as const;
const statusOf = (pkg: Component) => pkg.advisories.length ? 'Con avisos'
  : pkg.checked ? 'Sin coincidencias' : 'Sin datos de avisos';
const relationOf = (pkg: Component) => pkg.direct ? 'Directa' : 'Transitiva';

function Inventory({ report, language }: { report: ScaReport; language: string }) {
  const t = useContext(Labels);
  const formatter = new Intl.DateTimeFormat(language, { dateStyle: 'medium', timeStyle: 'short' });
  function date(value: string | null) {
    if (!value) return t('Sin datos');
    const instant = Date.parse(value);
    return Number.isFinite(instant) ? <time dateTime={value}>{formatter.format(instant)}</time> : value;
  }
  const [search, setSearch] = useState('');
  const [ecosystem, setEcosystem] = useState('');
  const [relation, setRelation] = useState('');
  const [status, setStatus] = useState('');
  const [limit, setLimit] = useState(50);
  const { packages } = report;
  const ecosystems = [...new Set(packages.map(pkg => pkg.ecosystem))].sort();
  const query = search.trim().toLowerCase();
  const matches = packages.filter(pkg => (!ecosystem || ecosystem === pkg.ecosystem)
    && (!relation || relation === relationOf(pkg))
    && (!status || (status === 'Actualización disponible' ? pkg.outdated : status === statusOf(pkg)))
    && (!query || [pkg.name, pkg.version, pkg.requirement, pkg.license].some(field => field?.toLowerCase().includes(query))
      || pkg.advisories.some(advisory => advisory.id.toLowerCase().includes(query))));
  const metrics: [Label, number][] = [
    ['Archivos incluidos', report.files], ['Paquetes', packages.length],
    ['Con avisos', packages.filter(pkg => pkg.advisories.length).length],
    ['Actualización disponible', packages.filter(pkg => pkg.outdated).length],
    ['Errores', report.errors],
  ];
  return <>
    <section className="panel">
      <dl className="metrics">{metrics.map(([label, value]) =>
        <div key={label}><dt>{t(label)}</dt><dd>{value}</dd></div>)}</dl>
      <p className="px-5 pb-4 text-sm" role="status">
        {report.partial && <strong className="error block mb-1">{t('Análisis parcial. Pueden faltar paquetes o datos de avisos.')}</strong>}
        {t('Actualización más reciente')}: {date(report.updatedAt)}
      </p>
    </section>
    {!packages.length ? <p className="notice">{t('No se detectaron paquetes.')}</p> :
      <section className="panel preferences">
        <div className="flex flex-wrap gap-3 text-sm" onChange={() => setLimit(50)}>
          <label className="flex-1 min-w-[165px]">{t('Buscar paquete')}
            <input type="search" autoComplete="off" spellCheck={false} placeholder={t('Nombre, versión, licencia o aviso')}
              value={search} onChange={e => setSearch(e.target.value)} />
          </label>
          <label>{t('Ecosistema')}
            <select value={ecosystem} onChange={e => setEcosystem(e.target.value)}>
              <option value="">{t('Todos')}</option>
              {ecosystems.map(name => <option key={name}>{name}</option>)}
            </select>
          </label>
          <label>{t('Relación')}
            <select value={relation} onChange={e => setRelation(e.target.value)}>
              <option value="">{t('Todas')}</option>
              <option value="Directa">{t('Directa')}</option>
              <option value="Transitiva">{t('Transitiva')}</option>
            </select>
          </label>
          <label>{t('Estado')}
            <select value={status} onChange={e => setStatus(e.target.value)}>
              <option value="">{t('Todos')}</option>
              {(['Con avisos', 'Sin coincidencias', 'Sin datos de avisos', 'Actualización disponible'] as const)
                .map(label => <option key={label} value={label}>{t(label)}</option>)}
            </select>
          </label>
        </div>
        <div className="flex items-center justify-between gap-2">
          <h2 aria-live="polite">{t('Paquetes')} · {matches.length} / {packages.length}</h2>
          <button className="secondary" disabled={!search && !ecosystem && !relation && !status} onClick={() => {
            setSearch(''); setEcosystem(''); setRelation(''); setStatus(''); setLimit(50);
          }}>{t('Borrar filtros')}</button>
        </div>
        {!matches.length && <p>{t('No hay paquetes con estos filtros.')}</p>}
        <ul className="package-list">
          {matches.slice(0, limit).map((pkg, i) => <li className="row flex-wrap text-sm" key={`${pkg.ecosystem}:${pkg.name}:${pkg.version}:${i}`}>
            <div className="flex-1 min-w-[180px]">
              <h3 className="font-mono">{pkg.name}</h3>
              <p>{pkg.ecosystem} · {t(relationOf(pkg))} · {t('Licencia')}: {pkg.license ?? t('Sin datos')}</p>
              <p>{t('Versión instalada')}: {pkg.version ?? t('Sin datos')}</p>
              <p>{t('Versión solicitada')}: {pkg.requirement ?? '—'} · {t('Versión más reciente')}: {pkg.latest ?? '—'}</p>
              {pkg.outdated && <strong>{t('Actualización disponible')}</strong>}
            </div>
            <div>
              <strong className={pkg.advisories.length ? 'error' : ''}>{t(statusOf(pkg))}</strong>
              <p>{t('Fecha de los datos')}: {date(pkg.updatedAt)}</p>
            </div>
            {!!pkg.advisories.length && <details className="w-full">
              <summary>{t('Avisos')} ({pkg.advisories.length})</summary>
              {pkg.advisories.map((advisory, index) => <div className="notice mt-2" key={index}>
                <strong>{advisory.id}</strong> · {t('Gravedad')}: {advisory.severity ?? t('Sin datos')}
                <p>{t('Versiones afectadas')}: {advisory.affected} · {t('Corregido en')}: {advisory.fixed ?? t('Sin datos')}</p>
                <p>{t('Referencia')}: {advisory.reference}</p>
              </div>)}
            </details>}
          </li>)}
        </ul>
        {matches.length > limit && <button className="secondary" onClick={() => setLimit(limit + 50)}>{t('Mostrar más')}</button>}
      </section>}
  </>;
}

export function Dependencies({ active, projects, exclusions, blocked, busy, language, navigate }: {
  active: boolean; projects: Project[]; exclusions: Record<number, string[]>; blocked: boolean; busy: boolean; language: string;
  navigate: (page: 'Proyectos' | 'Dependencias') => void;
}) {
  const t = useContext(Labels);
  const [id, setId] = useState<number>();
  const project = projects.find(p => p.id === id) ?? projects[0];
  const patterns = project && exclusions[project.id];
  const [report, setReport] = useState<ScaReport>();
  const [confirm, setConfirm] = useState(false);
  const [pending, setPending] = useState<keyof typeof progress>();
  const [error, setError] = useState<Label>();
  const generation = useRef(0);
  const locked = busy || blocked || !!pending;

  // Keep a scan across navigation, but never carry consent or a pending download to another page.
  useLayoutEffect(() => {
    setConfirm(false);
    if (!active && pending === 'download') generation.current++;
  }, [active, pending]);
  useLayoutEffect(() => {
    setConfirm(false);
    setReport(undefined);
    setError(undefined);
    return () => { generation.current++; };
  }, [project?.id, project?.path, patterns, blocked]);

  async function run(action: keyof typeof progress) {
    if (!project || locked || (action === 'online' && !confirm)) return;
    const token = generation.current;
    setError(undefined);
    setPending(action);
    try {
      if (action === 'download') {
        const json = await dependencySbom(project.id);
        if (token !== generation.current) return;
        const link = document.createElement('a');
        link.href = URL.createObjectURL(new Blob([json], { type: 'application/json' }));
        link.download = `aegislab-${project.id}.cdx.json`;
        window.setTimeout(() => URL.revokeObjectURL(link.href), 30000);
        link.click();
      } else {
        setReport(undefined);
        const result = await scanDependencies(project.id, action === 'online', patterns ?? []);
        if (token === generation.current) setReport(result);
      }
    } catch {
      if (token === generation.current) setError(action === 'download'
        ? 'No se pudo descargar el SBOM.' : 'No se pudieron analizar las dependencias.');
    } finally { setPending(undefined); }
  }

  if (!active) return pending && pending !== 'download' && !blocked ?
    <button className="secondary justify-self-start" onClick={() => navigate('Dependencias')}>
      <Boxes />{t(progress[pending])}
    </button> : null;
  return <>
    <h1>{t('Dependencias')}</h1>
    {!isTauri() ? <div className="empty panel"><Laptop /><h2>{t('Solo escritorio')}</h2><p>{t(local)}</p></div>
      : !project ? <div className="empty panel"><Folder /><h2>{t('No hay proyectos registrados')}</h2>
        <button className="primary mt-4" onClick={() => navigate('Proyectos')}>{t('Gestionar proyectos')}</button>
      </div> : <>
        <section className="panel preferences">
          <label>{t('Proyecto')}
            <select disabled={locked || confirm} value={project.id} onChange={e => setId(Number(e.target.value))}>
              {projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
            </select>
          </label>
          <p className="font-mono text-sm">{project.path}</p>
          {confirm ? <div className="notice grid gap-3" role="group" aria-labelledby="public-query" aria-describedby="public-disclosure">
            <h3 id="public-query">{t('¿Consultar fuentes públicas?')}</h3>
            <p id="public-disclosure">{t(disclosure)}</p>
            <div className="actions flex-wrap">
              <button autoFocus className="secondary" onClick={() => setConfirm(false)}>{t('Cancelar')}</button>
              <button className="primary" disabled={locked} onClick={() => void run('online')}>{t('Enviar y actualizar')}</button>
            </div>
          </div> : <>
            <p>{t(local)}</p>
            <div className="flex flex-wrap gap-2">
              <button className="primary" disabled={locked} onClick={() => void run('offline')}><ScanLine />{t('Analizar sin conexión')}</button>
              <button className="secondary" disabled={locked} onClick={() => setConfirm(true)}><RefreshCw />{t('Actualizar datos públicos')}</button>
              {report && <button className="secondary" disabled={locked} onClick={() => void run('download')}>
                <Download />{t('Descargar SBOM del último análisis')} · CycloneDX JSON
              </button>}
            </div>
          </>}
          {pending && !blocked && <p role="status">{t(progress[pending])}</p>}
          {error && <p className="error" role="alert">{t(error)}</p>}
        </section>
        {report && <Inventory report={report} language={language} />}
      </>}
  </>;
}
