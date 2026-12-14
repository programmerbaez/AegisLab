import { useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import {
  Activity, ArrowLeft, ArrowUpRight, Bell, Boxes, BrainCircuit, ChartNoAxesCombined,
  ChevronRight, CircleCheck, CodeXml, Cpu, Database,
  FileText, Folder, FolderKanban, History, House, KeyRound, Laptop, LockKeyhole,
  Network, PanelLeft, Pencil, Plus, Puzzle, Radar, RefreshCw, ScanLine, Settings, SlidersHorizontal,
  ShieldAlert, Shuffle, OctagonX, Trash2, X, type LucideIcon,
} from 'lucide-react';
import {
  addProject, backup, clearCache, defaults, exportPreferences, getPreferences, getProjects,
  getStatus, getStorage, importPreferences, removeProject, resetPreferences, setPreferences,
  securityStopped, stopAll, resumeOperations,
  cancelDetection, detectProject, updateProject, type AppStatus, type Detection, type Preferences, type Project,
} from './ipc';
import { DetectionResults } from './DetectionResults';
import { Audits, NewAudit } from './Audits';
import { ApiLab } from './ApiLab';
import { DatabaseLab } from './DatabaseLab';
import { PerformanceLab } from './PerformanceLab';
import { Dependencies } from './Dependencies';
import { Assistant } from './Assistant';
import { Labels, translate, type Label } from './labels';
import { Recovery, SettingsPanel, Setup, themes, type Operation, type StorageInfo } from './Preferences';
import { Reports } from './Reports';

const desktop = isTauri();
const groups = [
  ['Espacio de trabajo', [
    ['Inicio', House], ['Proyectos', FolderKanban], ['Nueva auditoría', ScanLine],
    ['Auditorías activas', Activity],
  ]],
  ['Análisis', [
    ['Vulnerabilidades', ShieldAlert], ['Código fuente', CodeXml], ['Autenticación', KeyRound],
    ['API y comunicaciones', Network], ['Bases de datos', Database], ['Dependencias', Boxes],
    ['Rendimiento', ChartNoAxesCombined], ['Fuzzing', Shuffle],
  ]],
  ['Herramientas', [
    ['Asistente IA', BrainCircuit], ['Informes', FileText], ['Historial', History],
    ['Integraciones', Puzzle],
  ]],
] as const;
type Page = typeof groups[number][1][number][0] | 'Configuración';
const available = (page: Page) => ['Inicio', 'Proyectos', 'Nueva auditoría', 'Auditorías activas', 'Código fuente', 'API y comunicaciones', 'Bases de datos', 'Informes', 'Dependencias', 'Rendimiento', 'Configuración', 'Asistente IA'].includes(page);
type Popup = 'Registrar proyecto' | 'Notificaciones' | '¿Reactivar las operaciones?' | Operation |
  { action: 'Editar proyecto' | '¿Quitar proyecto?' | 'Exclusiones'; project: Project };
type Reading = 'Detectando…' | 'Detección cancelada.' | 'Exclusiones actualizadas. Vuelve a detectar para ver los resultados.' |
  'No se pudo detectar el proyecto. Revisa la ruta, los permisos y las exclusiones.' | Detection;

function Modal({ title, close, children }: { title: string; close: () => void; children: ReactNode }) {
  const t = useContext(Labels);
  const dialog = useRef<HTMLDivElement>(null);
  // Monterey 12.0 no admite showModal() ni inert.
  useLayoutEffect(() => {
    const box = dialog.current!;
    const focusFirst = () => (box.querySelector<HTMLElement>('[data-first]') ?? box).focus();
    focusFirst();
    function contain(event: FocusEvent) {
      if (!box.contains(event.target as Node)) focusFirst();
    }
    document.addEventListener('focusin', contain);
    return () => document.removeEventListener('focusin', contain);
  }, []);
  return <div className="backdrop" onMouseDown={e => { if (e.target === e.currentTarget) close(); }}>
    <div className="panel modal" ref={dialog} tabIndex={-1} role="dialog" aria-modal="true"
      aria-labelledby="modal-title" onKeyDown={e => {
        if (e.key === 'Escape') close();
        if (e.key !== 'Tab') return;
        const items = Array.from(e.currentTarget.querySelectorAll<HTMLElement>('input:enabled,textarea:enabled,button:enabled'));
        if (!items.length) return;
        const index = items.indexOf(document.activeElement as HTMLElement);
        e.preventDefault();
        items[(index + (e.shiftKey ? -1 : 1) + items.length) % items.length].focus();
      }}>
      <div className="flex items-center justify-between mb-4">
        <h2 id="modal-title">{title}</h2>
        <button className="icon" aria-label={t('Cerrar')} onClick={close}><X /></button>
      </div>
      {children}
    </div>
  </div>;
}

function Register({ projects, current, save, close, busy }: {
  current?: Project;
  projects: Project[]; save: (name: string, path: string) => void; close: () => void; busy: boolean;
}) {
  const t = useContext(Labels);
  const [error, setError] = useState<Label | null>(null);
  return <form className="grid gap-4" onSubmit={e => {
    e.preventDefault();
    const data = new FormData(e.currentTarget);
    const name = String(data.get('name')).trim();
    const path = String(data.get('path'));
    const windows = /^[a-z]:[\\/]/i.test(path);
    if (!name) return setError('Escribe un nombre para el proyecto.');
    if (!(windows || /^\/(?![\\/])/.test(path)) || /(?:^|[\\/])\.{1,2}(?:[\\/]|$)/.test(path)
      || (windows && /[<>:"|?*]/.test(path.slice(2)))) {
      return setError('Usa una ruta local absoluta, sin segmentos «.» ni «..».');
    }
    const key = (value: string) => (windows ? value.toLowerCase().replace(/\\/g, '/') : value).replace(/\/+$/, '');
    if (projects.some(p => p.id !== current?.id && key(p.path) === key(path))) return setError('Esta ruta ya está registrada.');
    setError(null);
    save(name, path);
  }}>
    <ProjectNotice inForm />
    <p>{t('No incluyas secretos en el nombre ni en la ruta.')}</p>
    <label>{t('Nombre del proyecto')}<input data-first name="name" defaultValue={current?.name} required maxLength={100} autoComplete="off" /></label>
    <label>{t('Ruta local absoluta')}<input name="path" defaultValue={current?.path} required autoComplete="off" spellCheck={false}
      placeholder={`/Users/ana/proyecto ${t('o')} C:\\Proyectos\\app`} /></label>
    <label className="flex items-start gap-2 font-normal">
      <input type="checkbox" required />{t('Tengo autorización para trabajar con este proyecto local.')}
    </label>
    {error && <p className="error" role="alert">{t(error)}</p>}
    <div className="actions">
      <button type="button" className="secondary" onClick={close}>{t('Cancelar')}</button>
      <button className="primary" disabled={busy}>{t(current ? 'Guardar cambios' : 'Registrar proyecto')}</button>
    </div>
  </form>;
}

function ProjectNotice({ inForm = false }: { inForm?: boolean }) {
  const t = useContext(Labels);
  return desktop ? <div className="notice">
    <strong id={inForm ? undefined : 'read-notice'}>{t('Al seleccionar un proyecto, AegisLab leerá sus archivos locales automáticamente para detectar tecnologías.')}</strong>
    <p>{t('Puedes configurar exclusiones antes de seleccionarlo. No se ejecuta código ni se realizan auditorías.')}</p>
    <p>{t('El nombre y la ruta se guardan en este equipo.')}</p>
  </div> : <p>{t('Registro temporal. Al cerrar o recargar se pierde la lista.')} {t('No se comprueba la ruta ni se leen archivos.')}</p>;
}

function ComponentState({ status, loading }: { status: AppStatus | null; loading: boolean }) {
  const t = useContext(Labels);
  const unknown = !desktop ? 'Solo escritorio' : loading ? 'Comprobando…' : 'Sin verificar';
  const rows: [LucideIcon, Label | 'SQLite', Label, boolean][] = [
    [Laptop, 'Interfaz', 'Disponible', true],
    [Cpu, 'Núcleo Rust', status ? 'Conectado' : unknown, !!status],
    [Database, 'SQLite', status ? (status.databaseReady ? 'Activo' : 'No disponible') : unknown, !!status?.databaseReady],
    [Radar, 'Auditorías', status ? 'Inventario y calidad' : unknown, false],
  ];
  return <section className="panel">
    <h2 className="panel-title"><Activity />{t('Estado de componentes')}</h2>
    <ul className="states" aria-busy={loading}>
      {rows.map(([Icon, label, state, ok]) => <li key={label}>
        <Icon />{label === 'SQLite' ? label : t(label)}<span className={ok ? 'good' : ''}>{t(state)}</span>
      </li>)}
    </ul>
  </section>;
}

function Dashboard({ open, navigate, projects, children, busy }: {
  open: (popup: Popup, source: HTMLElement) => void; navigate: (page: Page) => void;
  projects: Project[]; children: ReactNode; busy: boolean;
}) {
  const t = useContext(Labels);
  const shortcuts: [Page, LucideIcon, Label][] = [
    ['Proyectos', Folder, projects.length ? 'Ver registro' : 'Gestionar proyectos'],
    ['Nueva auditoría', ScanLine, desktop ? 'Preparar plan' : 'Solo escritorio'],
    ['Configuración', Settings, 'Editar preferencias'],
  ];
  return <>
    <section className="hero">
      <div className="art" aria-hidden="true" />
      <div className="relative">
        <h1>{t('Bienvenido a')} <span>AegisLab</span></h1>
        <p>{t('Tu espacio local para la seguridad y fiabilidad del software.')}</p>
        <button className="primary" disabled={busy} onClick={e => open('Registrar proyecto', e.currentTarget)}>
          <Plus />{t('Registrar proyecto')}
        </button>
      </div>
    </section>
    <section>
      <h2 className="mb-3">{t('Accesos rápidos')}</h2>
      <div className="shortcuts">
        {shortcuts.map(([page, Icon, hint]) => available(page) ?
          <button className="panel shortcut" key={page} onClick={() => navigate(page)}>
            <span className="tile"><Icon /></span>
            <span>{t(page)}<small>{t(hint)}</small></span><ArrowUpRight />
          </button> :
          <div className="panel shortcut unavailable" key={page}>
            <span className="tile"><Icon /></span>
            <span>{t(page)}<small>{t(hint)}</small></span><LockKeyhole />
          </div>)}
      </div>
    </section>
    <div className="overview">
      <section className="panel flex flex-col">
        <div className="panel-title flex-wrap">
          <h2 className="flex items-center gap-2"><History />{t('Últimas auditorías')}</h2>
          <button className="secondary ml-auto" onClick={() => navigate('Auditorías activas')}>
            {t('Auditorías activas')}<ChevronRight />
          </button>
        </div>
        <Audits compact />
      </section>
      {children}
    </div>
  </>;
}

export default function App() {
  const [page, setPage] = useState<Page>('Inicio');
  const [sourceJob, setSourceJob] = useState<string>();
  const [startFull, setStartFull] = useState(false);
  const [collapsed, setCollapsed] = useState(() => window.innerWidth < 900);
  const [projects, setProjects] = useState<Project[]>([]);
  const [selected, setSelected] = useState<Project | null>(null);
  const [exclusions, setExclusions] = useState<Record<number, string[]>>({});
  const [reading, setReading] = useState<Reading>('Detectando…');
  const [cancelling, setCancelling] = useState(false);
  const [cancelError, setCancelError] = useState(false);
  const [security, setSecurity] = useState<'ready' | 'stopping' | 'stopped' | 'unknown'>('unknown');
  const blocked = desktop && security !== 'ready';
  const running = !!selected && (reading === 'Detectando…' || cancelling);
  const [popup, setPopup] = useState<Popup | null>(null);
  const [messages, setMessages] = useState<Label[]>([]);
  const [toast, setToast] = useState(false);
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [prefs, setPrefs] = useState(defaults);
  const [storage, setStorage] = useState<StorageInfo | null>(null);
  const [startupStorage, setStartupStorage] = useState<StorageInfo | null>(null);
  const { theme, language } = prefs;
  const t = translate(language);
  const [json, setJson] = useState('');
  const [loading, setLoading] = useState(desktop);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<Label | null>(null);
  const main = useRef<HTMLElement>(null);
  const trigger = useRef<HTMLElement | null>(null);
  const [retry, setRetry] = useState(0);

  useEffect(() => {
    if (!desktop) return;
    let cancelled = false;
    setLoading(true);
    setError(null);
    const pathsRequest = getStorage();
    Promise.all([getStatus(), getPreferences(), getProjects(), pathsRequest, securityStopped()]).then(([info, preferences, list, paths, stopped]) => {
      if (cancelled) return;
      setSecurity(stopped ? 'stopped' : 'ready');
      setStatus(info);
      setPrefs(preferences);
      setProjects(list);
      setStorage(paths);
      setLoading(false);
    }).catch(async () => {
      const paths = await pathsRequest.catch(() => null);
      if (cancelled) return;
      setStartupStorage(paths);
      setError('No se pudo cargar la información local.');
      setLoading(false);
    });
    return () => { cancelled = true; };
  }, [retry]);
  useLayoutEffect(() => { document.documentElement.lang = language; }, [language]);
  useLayoutEffect(() => {
    const dark = window.matchMedia('(prefers-color-scheme: dark)');
    const apply = () => {
      document.documentElement.dataset.theme = theme === 'system' ? (dark.matches ? 'dark' : 'light') : theme;
    };
    apply();
    dark.addEventListener('change', apply);
    return () => dark.removeEventListener('change', apply);
  }, [theme]);
  useLayoutEffect(() => {
    if (!popup && trigger.current) {
      (trigger.current.isConnected ? trigger.current : main.current)?.focus();
      trigger.current = null;
    }
  }, [popup]);
  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(false), 4000);
    return () => window.clearTimeout(timer);
  }, [messages, toast]);

  function notify(text: Label) {
    setMessages(items => [text, ...items.slice(0, 19)]);
    setToast(true);
  }
  async function change(next: Preferences) {
    setError(null);
    if (desktop && !next.setupComplete) {
      setPrefs(next);
      return;
    }
    setSaving(true);
    try {
      setPrefs(desktop ? await setPreferences(next) : next);
      notify(desktop ? 'Preferencias guardadas.' : 'Preferencias actualizadas para esta sesión.');
    } catch {
      setError('No se pudieron guardar las preferencias.');
      main.current?.scrollTo(0, 0);
    } finally { setSaving(false); }
  }
  function navigate(next: Page, jobId?: string) {
    setSourceJob(jobId);
    setStartFull(page === 'Código fuente' && next === 'Nueva auditoría');
    setPage(next);
    main.current?.scrollTo(0, 0);
    main.current?.focus();
  }
  function open(value: Popup, source: HTMLElement) {
    trigger.current = source;
    setToast(false);
    setError(null);
    setJson('');
    setPopup(value);
    if (value === 'Exportar JSON') {
      setSaving(true);
      exportPreferences().then(setJson).catch(() => setError('No se pudo completar la operación.'))
        .finally(() => setSaving(false));
    }
  }
  function close() {
    if (saving) return;
    setError(null);
    setJson('');
    setPopup(null);
  }
  async function detect(project: Project) {
    if (!desktop || running || blocked) return;
    setSelected(project);
    setReading('Detectando…');
    setCancelError(false);
    navigate('Proyectos');
    try {
      setReading(await detectProject(project.id, exclusions[project.id] ?? []));
    } catch (reason) {
      setReading(reason === 'cancelled' ? 'Detección cancelada.'
        : 'No se pudo detectar el proyecto. Revisa la ruta, los permisos y las exclusiones.');
    }
  }
  async function stop() {
    setCancelling(true);
    setCancelError(false);
    try { await cancelDetection(); }
    catch { setCancelError(true); }
    finally { setCancelling(false); }
  }
  async function halt() {
    setSecurity('stopping');
    try {
      await stopAll();
      setSecurity('stopped');
    } catch { setSecurity('unknown'); }
  }
  async function resume() {
    setSaving(true);
    setError(null);
    try {
      await resumeOperations();
      setSecurity('ready');
      close();
    } catch { setError('No se pudieron reactivar las operaciones.'); }
    finally { setSaving(false); }
  }
  async function updateProjects(details?: Omit<Project, 'id'>) {
    setSaving(true);
    setError(null);
    try {
      if (popup && typeof popup === 'object') {
        const { id } = popup.project;
        if (details) {
          setProjects(desktop ? await updateProject(id, details.name, details.path)
            : projects.map(p => p.id === id ? { ...details, id } : p));
          notify('Proyecto actualizado.');
        } else {
          setProjects(desktop ? await removeProject(id) : projects.filter(p => p.id !== id));
          setExclusions({ ...exclusions, [id]: [] });
          notify('Proyecto retirado del registro.');
        }
      } else if (details) {
        setProjects(desktop ? await addProject(details.name, details.path)
          : [{ ...details, id: (projects[0]?.id ?? 0) + 1 }, ...projects]);
        setSelected(null);
        setReading('Detectando…');
        navigate('Proyectos');
        notify(desktop ? 'Proyecto registrado.' : 'Proyecto registrado para esta sesión.');
      }
      close();
    } catch {
      setError('No se pudo actualizar el registro. Revisa los datos e inténtalo de nuevo.');
    } finally { setSaving(false); }
  }
  async function maintain(operation: Operation) {
    setSaving(true);
    setError(null);
    try {
      switch (operation) {
        case 'Crear copia': await backup(); notify('Copia creada.'); break;
        case 'Limpiar caché': await clearCache(); notify('Caché limpia.'); break;
        case 'Importar JSON': setPrefs(await importPreferences(json)); notify('Preferencias importadas.'); break;
        case 'Restaurar predeterminados': setPrefs(await resetPreferences()); notify('Preferencias restablecidas.'); break;
      }
      close();
    } catch {
      setError(operation === 'Importar JSON' ? 'No se pudo importar. Comprueba el formato y los valores del JSON.'
        : 'No se pudo completar la operación.');
    } finally { setSaving(false); }
  }
  function navItem(label: Page, Icon: LucideIcon) {
    const description = t(label) + (available(label) ? '' : ` · ${t('No disponible')}`);
    return <button key={label} aria-current={page === label ? 'page' : undefined}
      aria-label={description} title={description} onClick={() => navigate(label)}>
      <Icon />{!collapsed && t(label)}
    </button>;
  }
  const index = themes.findIndex(([value]) => value === theme);
  const [, themeName, ThemeIcon] = themes[index];
  const next = themes[(index + 1) % themes.length];
  const toggle = t(collapsed ? 'Expandir barra lateral' : 'Plegar barra lateral');
  const themeLabel = `${t('Tema')}: ${t(themeName)}. ${t('Cambiar a')} ${t(next[1])}`;
  const group = groups.find(([, items]) => items.some(([label]) => label === page));
  const PageIcon = group?.[1].find(([label]) => label === page)?.[1] ?? Settings;

  if (desktop && !storage) return <main className="setup">
    {loading ? <p role="status">{t('Cargando…')}</p> : <div className="panel preferences">
      {error && <p className="error" role="alert">{t(error)}</p>}
      {startupStorage?.recovery && <>
        <Recovery storage={startupStorage} language={language} />
        <p>{t('Directorio de copias')}: <span className="font-mono">{startupStorage.local}</span></p>
        <p>{t('Cierra AegisLab, conserva los archivos y vuelve a iniciar la aplicación.')}</p>
      </>}
      <button className="secondary" onClick={() => setRetry(n => n + 1)}>{t('Reintentar')}</button>
    </div>}
  </main>;
  if (desktop && !prefs.setupComplete) return <Labels.Provider value={t}>
    <Setup prefs={prefs} storage={storage} change={change} busy={saving} error={error} />
  </Labels.Provider>;
  return <Labels.Provider value={t}>
    <div className={`shell ${collapsed ? 'compact' : ''}`} aria-hidden={popup ? true : undefined}>
      <button className="skip primary" onClick={() => main.current?.focus()}>{t('Saltar al contenido')}</button>
      <aside>
        <div className="brand">
          <svg viewBox="0 0 32 36" aria-hidden="true">
            <path fill="currentColor" d="M16 1 31 6v10q0 12-15 19Q1 28 1 16V6Z"/>
            <path fill="white" d="m7 23 8-16h2l8 16h-4l-5-10-5 10Zm7-2 2-4 2 4Z"/>
          </svg>
          {!collapsed && 'AegisLab'}
        </div>
        <nav id="navigation" aria-label={t('Secciones')}>
          {groups.map(([groupName, links]) => <div key={groupName} role="group" aria-label={t(groupName)}>
            {!collapsed && <div className="group-title">{t(groupName)}</div>}
            {links.map(([label, Icon]) => navItem(label, Icon))}
          </div>)}
        </nav>
        <div className="footer">{navItem('Configuración', Settings)}</div>
      </aside>
      <div className="flex flex-col min-w-0 min-h-0">
        <header>
          <button className="icon" aria-label={toggle} title={toggle} aria-expanded={!collapsed}
            aria-controls="navigation" onClick={() => setCollapsed(!collapsed)}><PanelLeft /></button>
          <span className="crumb">{t(group?.[0] ?? 'Sistema')}<ChevronRight /></span>
          <strong>{t(page)}</strong>
          <span className="local"><Laptop />{t(desktop ? 'Entorno local' : 'Modo navegador')}</span>
          {desktop && (security === 'stopped' ?
            <button className="secondary" disabled={saving} onClick={e => open('¿Reactivar las operaciones?', e.currentTarget)}>
              {t('Reactivar')}
            </button> :
            <button className="secondary error" disabled={security === 'stopping'} onClick={() => void halt()}>
              <OctagonX />{t(security === 'stopping' ? 'Deteniendo…' : 'Detener todo')}
            </button>)}
          <button className="icon" aria-label={themeLabel} title={themeLabel} disabled={loading || saving}
            onClick={() => void change({ ...prefs, theme: next[0] })}><ThemeIcon /></button>
          <button className="icon" disabled={saving} aria-label={t('Notificaciones')} title={t('Notificaciones')}
            onClick={e => open('Notificaciones', e.currentTarget)}><Bell /></button>
        </header>
        {blocked && <div className="notice error text-center" role="alert">
          {t(security === 'unknown' ? 'No se pudo confirmar la parada. Vuelve a pulsar «Detener todo».'
            : security === 'stopping' ? 'Deteniendo…' : 'Detección y auditorías bloqueadas.')}
        </div>}
        <main ref={main} tabIndex={-1} aria-label={t(page)}>
          <div className="content">
            <Recovery storage={storage} language={language} />
            {error && !popup && <div className="panel error p-4" role="alert">{t(error)}</div>}
            {running && page !== 'Proyectos' && <button className="secondary justify-self-start" onClick={() => navigate('Proyectos')}>
              <Radar />{t(cancelling ? 'Cancelando…' : 'Detectando…')} {t('Ver proyecto')}
            </button>}
            <Dependencies active={page === 'Dependencias'} projects={projects} exclusions={exclusions} blocked={blocked}
              busy={running || saving} language={language} navigate={navigate} />
            {page === 'Asistente IA' && <Assistant />}
            {page === 'Dependencias' ? null : page === 'Inicio' ? <Dashboard open={open} navigate={navigate} projects={projects} busy={saving || running}>
              <ComponentState status={status} loading={loading} />
            </Dashboard> : page === 'Nueva auditoría' ? <NewAudit key={Number(blocked)} blocked={blocked} projects={projects} exclusions={exclusions}
              navigate={navigate} busy={running || saving} startFull={startFull}
              edit={(project, source) => open({ action: 'Exclusiones', project }, source)} />
            : page === 'API y comunicaciones' ? <ApiLab key={Number(blocked)} blocked={blocked} projects={projects} navigate={navigate} />
            : page === 'Informes' ? <Reports />
            : page === 'Bases de datos' ? <DatabaseLab key={`${page}-${blocked}`} reports={false}
              blocked={blocked} projects={projects} navigate={navigate} />
            : page === 'Rendimiento' ? <PerformanceLab appVersion={status?.version ?? '—'} />
            : page === 'Auditorías activas' || page === 'Código fuente' ? <>
              <div className="flex items-center justify-between flex-wrap gap-3">
                <h1>{t(page)}</h1>
                <button className="primary" onClick={() => navigate('Nueva auditoría')}><Plus />{t('Nueva auditoría')}</button>
              </div>
              {page === 'Código fuente' ? <Audits source initialJob={sourceJob} />
                : <Audits openSource={id => navigate('Código fuente', id)} />}
            </> : page === 'Proyectos' ? selected ? <>
              <div className="flex flex-wrap gap-3 justify-between">
                <button className="secondary" disabled={running} onClick={() => { setSelected(null); setReading('Detectando…'); navigate('Proyectos'); }}>
                  <ArrowLeft />{t('Proyectos')}
                </button>
                <div className="actions flex-wrap">
                  <button className="secondary" disabled={running || saving}
                    onClick={e => open({ action: 'Exclusiones', project: selected }, e.currentTarget)}>
                    <SlidersHorizontal />{t('Exclusiones')} ({exclusions[selected.id]?.length ?? 0})
                  </button>
                  {running ? <button className="secondary error" disabled={cancelling} onClick={() => void stop()}>
                    <X />{t(cancelling ? 'Cancelando…' : 'Cancelar')}
                  </button> : <button className="primary" disabled={saving || blocked} aria-describedby="read-again" onClick={() => void detect(selected)}>
                    <RefreshCw />{t('Volver a detectar')}
                  </button>}
                </div>
              </div>
              <div className="project-name">
                <h1>{selected.name}</h1><p className="font-mono">{selected.path}</p>
                <small id="read-again">{t('La detección lee archivos locales. Vuelve a detectar si cambian los archivos.')}</small>
              </div>
              {running && cancelError && <p className="error" role="alert">{t('No se pudo cancelar. Inténtalo de nuevo.')}</p>}
              <p className="notice" role="status">{t(cancelling ? 'Cancelando…' : typeof reading === 'string' ? reading : 'Detección finalizada.')}</p>
              {typeof reading === 'object' && <DetectionResults result={reading} language={language} />}
            </> : <>
              <div className="flex flex-wrap items-center justify-between gap-3">
                <h1>{t('Proyectos')}</h1>
                <button className="primary" disabled={saving} onClick={e => open('Registrar proyecto', e.currentTarget)}>
                  <Plus />{t('Registrar proyecto')}
                </button>
              </div>
              <ProjectNotice />
              {projects.length ? <ul className="panel project-list">
                {projects.map(project => <li className="row" key={project.id}>
                  <span className="tile"><Folder /></span>
                  <div className="min-w-0 flex-1"><h3>{project.name}</h3><p className="font-mono">{project.path}</p></div>
                  {desktop && <button className="secondary" disabled={saving || blocked} aria-describedby="read-notice"
                    aria-label={`${t('Seleccionar')} ${project.name}`} onClick={() => void detect(project)}>{t('Seleccionar')}<ChevronRight /></button>}
                  {desktop && <button className="secondary" disabled={saving} title={t('Exclusiones')} aria-label={`${t('Exclusiones')} ${project.name}`}
                    onClick={e => open({ action: 'Exclusiones', project }, e.currentTarget)}><SlidersHorizontal />{t('Exclusiones')} ({exclusions[project.id]?.length ?? 0})</button>}
                  <button className="icon" disabled={saving} title={t('Editar proyecto')} aria-label={`${t('Editar proyecto')} ${project.name}`}
                    onClick={e => open({ action: 'Editar proyecto', project }, e.currentTarget)}><Pencil /></button>
                  <button className="icon error" disabled={saving} aria-label={`${t('Quitar')} ${project.name}`} title={t('Quitar del registro')}
                    onClick={e => open({ action: '¿Quitar proyecto?', project }, e.currentTarget)}><Trash2 /></button>
                </li>)}
              </ul> : <div className="empty panel"><Folder /><h3>{t('No hay proyectos registrados')}</h3>
                <p>{t('Registra un proyecto local para verlo aquí.')}</p></div>}
            </> : page === 'Configuración' ? <>
              <h1>{t('Configuración')}</h1>
              <SettingsPanel prefs={prefs} storage={storage} change={change} open={open} busy={saving} />
              {status && <p>AegisLab v{status.version} · {status.platform} / {status.architecture}</p>}
            </> : <>
              <h1>{t(page)}</h1>
              <section className="empty panel"><PageIcon /><h2>{t('No disponible')}</h2>
                <p>{t('Esta función aún no está implementada en AegisLab.')}</p>
                <button className="secondary mt-4" onClick={() => navigate('Inicio')}>{t('Volver al inicio')}</button>
              </section>
            </>}
          </div>
        </main>
      </div>
      <div role="status" className="toast">{toast && <><CircleCheck />{t(messages[0])}</>}</div>
    </div>
    {popup && <Modal title={t(typeof popup === 'string' ? popup : popup.action)} close={close}>
      {error && <p className="error mb-3" role="alert">{t(error)}</p>}
      {popup === '¿Reactivar las operaciones?' ? <>
        <p>{t('Se permitirán nuevas detecciones y auditorías. Los trabajos cancelados no se reiniciarán.')}</p>
        <div className="actions mt-5">
          <button className="secondary" data-first onClick={close}>{t('Cancelar')}</button>
          <button className="primary" disabled={saving} onClick={() => void resume()}>{t('Reactivar')}</button>
        </div>
      </> : popup === 'Notificaciones' ? messages.length ?
        <ol>{messages.map((message, i) => <li className="row" key={i}><CircleCheck />{t(message)}</li>)}</ol>
        : <p>{t('No hay notificaciones en esta sesión.')}</p>
        : popup === 'Registrar proyecto' || (typeof popup === 'object' && popup.action === 'Editar proyecto') ?
          <Register projects={projects} close={close} busy={saving} current={typeof popup === 'object' ? popup.project : undefined}
            save={(name, path) => void updateProjects({ name, path })} />
        : typeof popup === 'object' ? popup.action === 'Exclusiones' ? <form className="grid gap-4" onSubmit={e => {
          e.preventDefault();
          const patterns = String(new FormData(e.currentTarget).get('patterns')).split('\n').filter(line => line.trim());
          if (patterns.join('\n') !== (exclusions[popup.project.id] ?? []).join('\n')) {
            setExclusions({ ...exclusions, [popup.project.id]: patterns });
            if (selected?.id === popup.project.id) setReading('Exclusiones actualizadas. Vuelve a detectar para ver los resultados.');
          }
          close();
        }}>
          <strong>{popup.project.name}</strong>
          <p id="patterns-note">{t('Un patrón de tipo .gitignore por línea. Solo para este proyecto durante esta sesión.')}</p>
          <label>{t('Patrones de exclusión')}
            <textarea data-first name="patterns" rows={6} autoComplete="off" spellCheck={false} aria-describedby="patterns-note"
              placeholder={'build/\n*.log'} defaultValue={exclusions[popup.project.id]?.join('\n')} />
          </label>
          <div className="actions">
            <button type="button" className="secondary" onClick={close}>{t('Cancelar')}</button>
            <button className="primary">{t('Guardar cambios')}</button>
          </div>
        </form> : <>
          <p>{t('Se quitará del registro:')} <strong>{popup.project.name}</strong>. {t('Se borrará su historial de auditorías, no los archivos del proyecto.')}</p>
          <div className="actions mt-5">
            <button className="secondary" data-first onClick={close}>{t('Cancelar')}</button>
            <button className="primary danger" disabled={saving} onClick={() => void updateProjects()}>{t('Quitar proyecto')}</button>
          </div>
        </> : <div className="grid gap-4">
          {popup === 'Exportar JSON' && <p>{t('Solo preferencias. No incluye proyectos, rutas ni secretos.')}</p>}
          {popup === 'Importar JSON' && <>
            <p>{t('Pega solo el JSON de preferencias exportado por AegisLab. Se sustituirán las preferencias actuales.')}</p>
            <p>{t('Importa solo JSON de confianza. Puede activar una segunda copia en Documentos.')} {t('El sistema podría sincronizar la segunda copia de Documentos con la nube.')}</p>
          </>}
          {(popup === 'Exportar JSON' || popup === 'Importar JSON') &&
            <label>{t('Configuración en JSON')}
              <textarea data-first rows={8} autoComplete="off" spellCheck={false} value={json}
                readOnly={popup === 'Exportar JSON' || saving} onChange={e => setJson(e.target.value)} />
            </label>}
          {popup === 'Crear copia' && storage && <>
            <strong>{t('Directorio de destino')}</strong>
            <p className="font-mono">{storage.local}</p>
            {prefs.storage === 'documents' && <>
              <p className="font-mono">{storage.documents}</p>
              <p>{t('El sistema podría sincronizar la segunda copia de Documentos con la nube.')}</p>
            </>}
          </>}
          {popup === 'Limpiar caché' && <p>{t('Se eliminarán los datos temporales de AegisLab. Se conservarán proyectos, preferencias y copias.')}</p>}
          {popup === 'Restaurar predeterminados' && <p>{t('Se restablecerán las preferencias sin borrar proyectos ni repetir la configuración inicial.')}</p>}
          <div className="actions">
            <button className="secondary" data-first onClick={close}>{t(popup === 'Exportar JSON' ? 'Cerrar' : 'Cancelar')}</button>
            {popup !== 'Exportar JSON' && <button className={`primary ${popup === 'Crear copia' ? '' : 'danger'}`}
              disabled={saving || (popup === 'Importar JSON' && !json.trim())} onClick={() => void maintain(popup)}>
              {t(popup)}
            </button>}
          </div>
        </div>}
    </Modal>}
  </Labels.Provider>;
}
