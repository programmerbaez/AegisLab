import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import {
  Activity, ArrowUpRight, Bell, Boxes, BrainCircuit, ChartNoAxesCombined,
  Check, ChevronRight, CircleCheck, ClipboardList, CodeXml, Cpu, Database,
  FileText, Folder, FolderKanban, History, House, KeyRound, Laptop, LockKeyhole,
  MonitorCog, Moon, Network, PanelLeft, Plus, Puzzle, Radar, ScanLine, Settings,
  ShieldAlert, Shuffle, Sun, Trash2, X, type LucideIcon,
} from 'lucide-react';
import { getPreferences, getStatus, setPreferences, type AppStatus, type Theme } from './ipc';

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
const available = (page: Page) => ['Inicio', 'Proyectos', 'Configuración'].includes(page);
const themes = [
  ['system', 'Automático', MonitorCog], ['light', 'Claro', Sun], ['dark', 'Oscuro', Moon],
] as const;
type Project = { name: string; path: string };
type Popup = 'Registrar proyecto' | 'Notificaciones' | Project;

function Modal({ title, close, children }: { title: string; close: () => void; children: ReactNode }) {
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
        const items = Array.from(e.currentTarget.querySelectorAll<HTMLElement>('input,button:enabled'));
        const index = items.indexOf(document.activeElement as HTMLElement);
        e.preventDefault();
        items[(index + (e.shiftKey ? -1 : 1) + items.length) % items.length].focus();
      }}>
      <div className="flex items-center justify-between mb-4">
        <h2 id="modal-title">{title}</h2>
        <button className="icon" aria-label="Cerrar" onClick={close}><X /></button>
      </div>
      {children}
    </div>
  </div>;
}

function Register({ projects, save, close }: {
  projects: Project[]; save: (project: Project) => void; close: () => void;
}) {
  const [error, setError] = useState('');
  return <form className="grid gap-4" onSubmit={e => {
    e.preventDefault();
    const data = new FormData(e.currentTarget);
    const name = String(data.get('name')).trim();
    const path = String(data.get('path')).trim();
    const windows = /^[a-z]:[\\/]/i.test(path);
    if (!name) return setError('Escribe un nombre para el proyecto.');
    if (!(windows || /^\/(?![\\/])/.test(path)) || /(?:^|[\\/])\.{1,2}(?:[\\/]|$)/.test(path)
      || (windows && /[<>:"|?*]/.test(path.slice(2)))) {
      return setError('Usa una ruta local absoluta, sin segmentos «.» ni «..».');
    }
    const key = (value: string) => (windows ? value.toLowerCase().replace(/\\/g, '/') : value).replace(/\/+$/, '');
    if (projects.some(p => key(p.path) === key(path))) return setError('Esta ruta ya está registrada.');
    save({ name, path });
  }}>
    <p>Solo se guardan el nombre y la ruta en esta sesión. No se comprueba la ruta ni se leen archivos.</p>
    <label>Nombre del proyecto<input data-first name="name" required maxLength={100} autoComplete="off" /></label>
    <label>Ruta local absoluta<input name="path" required autoComplete="off" spellCheck={false}
      placeholder="/Users/ana/proyecto o C:\Proyectos\app" /></label>
    <label className="flex items-start gap-2 font-normal">
      <input type="checkbox" required />Tengo autorización para trabajar con este proyecto local.
    </label>
    {error && <p className="error" role="alert">{error}</p>}
    <div className="actions">
      <button type="button" className="secondary" onClick={close}>Cancelar</button>
      <button className="primary">Registrar proyecto</button>
    </div>
  </form>;
}

function ComponentState({ status, loading }: { status: AppStatus | null; loading: boolean }) {
  const unknown = !desktop ? 'Solo escritorio' : loading ? 'Comprobando…' : 'Sin verificar';
  const rows: [LucideIcon, string, string, boolean][] = [
    [Laptop, 'Interfaz', 'Disponible', true],
    [Cpu, 'Núcleo Rust', status ? 'Conectado' : unknown, !!status],
    [Database, 'SQLite', status ? (status.databaseReady ? 'Activo' : 'No disponible') : unknown, !!status?.databaseReady],
    [Radar, 'Auditorías', 'No disponible', false],
  ];
  return <section className="panel">
    <h2 className="panel-title"><Activity />Estado de componentes</h2>
    <ul className="states" aria-busy={loading}>
      {rows.map(([Icon, label, state, ok]) => <li key={label}>
        <Icon />{label}<span className={ok ? 'good' : ''}>{state}</span>
      </li>)}
    </ul>
  </section>;
}

function Dashboard({ open, navigate, projects, children }: {
  open: (popup: Popup, source: HTMLElement) => void; navigate: (page: Page) => void;
  projects: Project[]; children: ReactNode;
}) {
  const shortcuts: [Page, LucideIcon, string][] = [
    ['Proyectos', Folder, projects.length ? 'Ver registro de sesión' : 'Gestionar proyectos'],
    ['Nueva auditoría', ScanLine, 'No disponible'],
    ['Configuración', Settings, 'Cambiar apariencia'],
  ];
  return <>
    <section className="hero">
      <div className="art" aria-hidden="true" />
      <div className="relative">
        <h1>Bienvenido a <span>AegisLab</span></h1>
        <p>Tu espacio local para la seguridad y fiabilidad del software.</p>
        <button className="primary" onClick={e => open('Registrar proyecto', e.currentTarget)}>
          <Plus />Registrar proyecto
        </button>
      </div>
    </section>
    <section>
      <h2 className="mb-3">Accesos rápidos</h2>
      <div className="shortcuts">
        {shortcuts.map(([page, Icon, hint]) => available(page) ?
          <button className="panel shortcut" key={page} onClick={() => navigate(page)}>
            <span className="tile"><Icon /></span>
            <span>{page}<small>{hint}</small></span><ArrowUpRight />
          </button> :
          <div className="panel shortcut unavailable" key={page}>
            <span className="tile"><Icon /></span>
            <span>{page}<small>{hint}</small></span><LockKeyhole />
          </div>)}
      </div>
    </section>
    <div className="overview">
      <section className="panel flex flex-col">
        <h2 className="panel-title"><History />Últimas auditorías</h2>
        <div className="empty">
          <ClipboardList />
          <h3>Sin auditorías para mostrar</h3>
          <p>Las auditorías aún no están disponibles.</p>
        </div>
      </section>
      {children}
    </div>
  </>;
}

export default function App() {
  const [page, setPage] = useState<Page>('Inicio');
  const [collapsed, setCollapsed] = useState(() => window.innerWidth < 900);
  const [projects, setProjects] = useState<Project[]>([]);
  const [popup, setPopup] = useState<Popup | null>(null);
  const [messages, setMessages] = useState<string[]>([]);
  const [toast, setToast] = useState(false);
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [theme, setTheme] = useState<Theme>('system');
  const [loading, setLoading] = useState(desktop);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const main = useRef<HTMLElement>(null);
  const trigger = useRef<HTMLElement | null>(null);
  const [retry, setRetry] = useState(0);

  useEffect(() => {
    if (!desktop) return;
    let cancelled = false;
    setLoading(true);
    setError('');
    Promise.allSettled([getStatus(), getPreferences()]).then(([info, prefs]) => {
      if (cancelled) return;
      if (info.status === 'fulfilled') setStatus(info.value);
      if (prefs.status === 'fulfilled') setTheme(prefs.value.theme);
      if (info.status === 'rejected' || prefs.status === 'rejected')
        setError('No se pudo consultar el estado o las preferencias locales.');
      setLoading(false);
    });
    return () => { cancelled = true; };
  }, [retry]);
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

  function notify(text: string) {
    setMessages(items => [text, ...items.slice(0, 19)]);
    setToast(true);
  }
  async function changeTheme(value: Theme) {
    if (value === theme) return;
    setSaving(true);
    try {
      setTheme(desktop ? (await setPreferences({ theme: value })).theme : value);
      if (status) setError('');
      notify(desktop ? 'Apariencia guardada.' : 'Apariencia actualizada para esta sesión.');
    } catch {
      setError('No se pudo guardar la apariencia.');
    } finally { setSaving(false); }
  }
  function navigate(next: Page) {
    setPage(next);
    main.current?.scrollTo(0, 0);
    main.current?.focus();
  }
  function open(value: Popup, source: HTMLElement) {
    trigger.current = source;
    setToast(false);
    setPopup(value);
  }
  const close = () => setPopup(null);
  function navItem(label: Page, Icon: LucideIcon) {
    const description = label + (available(label) ? '' : ' · No disponible');
    return <button key={label} aria-current={page === label ? 'page' : undefined}
      aria-label={description} title={description} onClick={() => navigate(label)}>
      <Icon />{!collapsed && label}
    </button>;
  }
  const index = themes.findIndex(([value]) => value === theme);
  const [, themeName, ThemeIcon] = themes[index];
  const next = themes[(index + 1) % themes.length];
  const toggle = collapsed ? 'Expandir barra lateral' : 'Plegar barra lateral';
  const themeLabel = `Tema: ${themeName}. Cambiar a ${next[1]}`;
  const group = groups.find(([, items]) => items.some(([label]) => label === page));
  const PageIcon = group?.[1].find(([label]) => label === page)?.[1] ?? Settings;

  return <>
    <div className={`shell ${collapsed ? 'compact' : ''}`} aria-hidden={popup ? true : undefined}>
      <button className="skip primary" onClick={() => main.current?.focus()}>Saltar al contenido</button>
      <aside>
        <div className="brand">
          <svg viewBox="0 0 32 36" aria-hidden="true">
            <path fill="currentColor" d="M16 1 31 6v10q0 12-15 19Q1 28 1 16V6Z"/>
            <path fill="white" d="m7 23 8-16h2l8 16h-4l-5-10-5 10Zm7-2 2-4 2 4Z"/>
          </svg>
          {!collapsed && 'AegisLab'}
        </div>
        <nav id="navigation" aria-label="Secciones">
          {groups.map(([groupName, links]) => <div key={groupName} role="group" aria-label={groupName}>
            {!collapsed && <div className="group-title">{groupName}</div>}
            {links.map(([label, Icon]) => navItem(label, Icon))}
          </div>)}
        </nav>
        <div className="footer">{navItem('Configuración', Settings)}</div>
      </aside>
      <div className="flex flex-col min-w-0 min-h-0">
        <header>
          <button className="icon" aria-label={toggle} title={toggle} aria-expanded={!collapsed}
            aria-controls="navigation" onClick={() => setCollapsed(!collapsed)}><PanelLeft /></button>
          <span className="crumb">{group?.[0] ?? 'Sistema'}<ChevronRight /></span>
          <strong>{page}</strong>
          <span className="local"><Laptop />{desktop ? 'Entorno local' : 'Modo navegador'}</span>
          <button className="icon" aria-label={themeLabel} title={themeLabel} disabled={loading || saving}
            onClick={() => void changeTheme(next[0])}><ThemeIcon /></button>
          <button className="icon" aria-label="Notificaciones" title="Notificaciones"
            onClick={e => open('Notificaciones', e.currentTarget)}><Bell /></button>
        </header>
        <main ref={main} tabIndex={-1} aria-label={page}>
          <div className="content">
            {error && <div className="panel error flex items-center justify-between p-4" role="alert">
              {error}<button className="secondary" disabled={loading || saving}
                onClick={() => setRetry(n => n + 1)}>Reintentar</button>
            </div>}
            {page === 'Inicio' ? <Dashboard open={open} navigate={navigate} projects={projects}>
              <ComponentState status={status} loading={loading} />
            </Dashboard> : page === 'Proyectos' ? <>
              <div className="flex flex-wrap items-center justify-between gap-3">
                <h1>Proyectos</h1>
                <button className="primary" onClick={e => open('Registrar proyecto', e.currentTarget)}>
                  <Plus />Registrar proyecto
                </button>
              </div>
              <p>Registro temporal de esta sesión. Al cerrar o recargar se pierde la lista. No se leen archivos.</p>
              {projects.length ? <ul className="panel">
                {projects.map(project => <li className="row" key={project.path}>
                  <span className="tile"><Folder /></span>
                  <div className="min-w-0 flex-1"><h3>{project.name}</h3><p className="font-mono">{project.path}</p></div>
                  <button className="icon error" aria-label={`Quitar ${project.name}`} title="Quitar del registro"
                    onClick={e => open(project, e.currentTarget)}><Trash2 /></button>
                </li>)}
              </ul> : <div className="empty panel"><Folder /><h3>No hay proyectos registrados</h3>
                <p>Registra un proyecto local para verlo aquí.</p></div>}
            </> : page === 'Configuración' ? <>
              <h1>Configuración</h1>
              <section className="panel p-5">
                <h2>Apariencia</h2>
                <p className="my-3">El modo automático sigue el tema del sistema.</p>
                <div className="flex flex-wrap gap-2" role="group" aria-label="Tema">
                  {themes.map(([value, label, Icon]) => <button className="secondary" key={value}
                    aria-pressed={theme === value} disabled={loading || saving}
                    onClick={() => void changeTheme(value)}>
                    <Icon />{label}{theme === value && <Check />}
                  </button>)}
                </div>
                <p className="mt-4" role="status">{loading ? 'Cargando…' : saving ? 'Guardando…' : desktop
                  ? 'La preferencia se guarda localmente en SQLite.' : 'En el navegador, el tema solo se aplica a esta sesión.'}</p>
              </section>
              {status && <p>AegisLab v{status.version} · {status.platform} / {status.architecture}</p>}
            </> : <>
              <h1>{page}</h1>
              <section className="empty panel"><PageIcon /><h2>No disponible</h2>
                <p>Esta función aún no está implementada en AegisLab.</p>
                <button className="secondary mt-4" onClick={() => navigate('Inicio')}>Volver al inicio</button>
              </section>
            </>}
          </div>
        </main>
      </div>
      <div role="status" className="toast">{toast && <><CircleCheck />{messages[0]}</>}</div>
    </div>
    {popup && <Modal title={typeof popup === 'string' ? popup : '¿Quitar proyecto?'} close={close}>
      {popup === 'Notificaciones' ? messages.length ?
        <ol>{messages.map((message, i) => <li className="row" key={i}><CircleCheck />{message}</li>)}</ol>
        : <p>No hay notificaciones en esta sesión.</p>
        : popup === 'Registrar proyecto' ? <Register projects={projects} close={close} save={project => {
          setProjects([project, ...projects]);
          close();
          navigate('Proyectos');
          notify('Proyecto registrado para esta sesión.');
        }} /> : <>
          <p>Se quitará <strong>{popup.name}</strong> del registro de sesión. No se eliminarán archivos.</p>
          <div className="actions mt-5">
            <button className="secondary" data-first onClick={close}>Cancelar</button>
            <button className="primary danger" onClick={() => {
              setProjects(projects.filter(p => p !== popup));
              close();
              notify('Proyecto retirado del registro.');
            }}>Quitar proyecto</button>
          </div>
        </>}
    </Modal>}
  </>;
}
