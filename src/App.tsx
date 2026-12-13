import { useEffect, useState } from 'react';
import { getStatus, getPreferences, setPreferences, type AppStatus, type Theme } from './ipc';
export default function App() {
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [theme, setTheme] = useState<Theme>('system');
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [page, setPage] = useState<'home' | 'settings'>('home');
  async function refresh() {
    setLoading(true); setError(''); setStatus(null);
    try { const [s, p] = await Promise.all([getStatus(), getPreferences()]); setStatus(s); setTheme(p.theme); }
    catch (e) { setError(String(e)); }
    finally { setLoading(false); }
  }
  useEffect(() => { void refresh(); }, []);
  useEffect(() => { document.documentElement.dataset.theme = theme; }, [theme]);
  async function changeTheme(value: Theme) {
    setSaving(true); setError('');
    try { const p = await setPreferences({theme: value}); setTheme(p.theme); }
    catch (e) { setError(String(e)); }
    finally { setSaving(false); }
  }
  return <div className="shell">
    <aside><div className="brand"><svg viewBox="0 0 40 40" width="38" aria-hidden="true"><path d="M20 3 35 9v11c0 8-7 14-15 17C12 34 5 28 5 20V9Z" fill="none" stroke="currentColor" strokeWidth="2.5"/><path d="m13 20 5 5 10-11" fill="none" stroke="currentColor" strokeWidth="2.5"/></svg><div><strong>AegisLab</strong><small>Security & Reliability</small></div></div>
    <div className="nav-label">ESPACIO DE TRABAJO</div><nav><button aria-current={page==='home'?'page':undefined} onClick={()=>setPage('home')}>Inicio</button><button aria-current={page==='settings'?'page':undefined} onClick={()=>setPage('settings')}>Configuración</button></nav>
    <div className="aside-footer">Procesamiento local<br/><small>Andrés Báez · Fase 01</small></div></aside>
    <main><header><span>Espacio de trabajo / {page==='home'?'Inicio':'Configuración'}</span><span className="pill">v{status?.version ?? '0.1.0'}</span></header>
    <section className="content">{error && <div className="error" role="alert">{error}<button onClick={()=>void refresh()} disabled={loading||saving}>Reintentar conexión</button></div>}
    {page==='home'?<><div className="eyebrow">LABORATORIO LOCAL · FUNDAMENTOS</div><h1>Bienvenido a AegisLab</h1><p className="lead">Una base modular para auditar la seguridad y fiabilidad de tus proyectos.</p><div className="cards"><article><small>Backend Rust</small><h2>{loading?'Conectando…':status?'Conectado':'No disponible'}</h2><p>Comunicación IPC con Tauri</p></article><article><small>Almacenamiento</small><h2>{status?.databaseReady?'SQLite activo':'Sin verificar'}</h2><p>Preferencias locales</p></article><article><small>Plataforma</small><h2>{status?`${status.platform} / ${status.architecture}`:'Sin verificar'}</h2><p>Detectada por Rust</p></article></div><article className="empty"><h2>Tu laboratorio está tomando forma</h2><p>Los motores de auditoría se incorporarán en fases posteriores. Esta versión no realiza escaneos ni genera resultados ficticios.</p><button onClick={()=>setPage('settings')}>Abrir configuración</button></article></>:<><div className="eyebrow">PREFERENCIAS LOCALES</div><h1>Configuración</h1><article><label htmlFor="theme">Apariencia</label><p>La selección se guarda en SQLite.</p><select id="theme" value={theme} disabled={!status||loading||saving} onChange={e=>void changeTheme(e.target.value as Theme)}><option value="system">Sistema</option><option value="light">Claro</option><option value="dark">Oscuro</option></select><p role="status">{saving?'Guardando…':status?'Almacenamiento conectado':'Almacenamiento no disponible'}</p></article></>}
    </section></main></div>;
}
