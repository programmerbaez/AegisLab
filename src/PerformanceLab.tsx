import { useEffect, useState } from 'react';
import { CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from 'recharts';
import { isTauri } from '@tauri-apps/api/core';
import { Activity, OctagonX, Play } from 'lucide-react';
import {
  performanceHistory, performanceSnapshot, performanceStart, performanceStop,
  type PerformanceConfig, type PerformanceResult, type PerformanceSnapshot,
} from './ipc';

const profiles = [
  ['basic', 'Rendimiento básico'], ['concurrency', 'Concurrencia controlada'],
  ['stability', 'Estabilidad (máx. 60 s)'], ['custom', 'Perfil personalizado'],
] as const;
const empty: PerformanceSnapshot = { running: false, profile: null, baseline: null, sample: null, series: [], result: null };
const clamp = (n: number, min: number, max: number) => Math.max(min, Math.min(max, n));
const fmt = (n?: number) => n == null || !Number.isFinite(n) ? '—' : n.toLocaleString(undefined, { maximumFractionDigits: 1 });

export function PerformanceLab({ appVersion }: { appVersion: string }) {
  const desktop = isTauri();
  const [state, setState] = useState(empty);
  const [history, setHistory] = useState<PerformanceResult[]>([]);
  const [profile, setProfile] = useState<string>('basic');
  const [config, setConfig] = useState<PerformanceConfig>({ durationSecs: 30, concurrency: 2, requestsPerSecond: 5 });
  const [error, setError] = useState('');
  useEffect(() => {
    let active = true;
    const refresh = () => {
      Promise.all([performanceSnapshot(), performanceHistory()]).then(([s, h]) => {
        if (active) { setState({ ...s, series: s.series.slice(-120) }); setHistory(h); }
      }).catch(() => { if (active) setError('No se pudo consultar el motor de rendimiento.'); });
    };
    if (desktop) refresh();
    const timer = desktop ? window.setInterval(refresh, 1000) : undefined;
    return () => { active = false; if (timer) window.clearInterval(timer); };
  }, [desktop]);
  async function start() {
    setError('');
    try { setState(await performanceStart(profile, profile === 'custom' ? {
      durationSecs: clamp(config.durationSecs, 1, 30), concurrency: clamp(config.concurrency, 1, 2),
      requestsPerSecond: clamp(config.requestsPerSecond, 1, 10),
    } : undefined)); }
    catch { setError('No se pudo iniciar la prueba.'); }
  }
  async function stop() {
    try { await performanceStop(); setState(await performanceSnapshot()); }
    catch { setError('No se pudo detener la prueba.'); }
  }
  const current = state.sample;
  const cards: [string, number | undefined, string][] = [
    ['CPU', current?.cpuPercent ?? undefined, '%'], ['RAM', current?.memoryUsedMb ?? undefined, 'MiB'],
    ['Procesos', current?.processes ?? undefined, ''], ['Hilos', current?.threads ?? undefined, ''],
    ['Operaciones sintéticas en memoria/s', current?.requestsPerSecond, ''],
    ['Errores', current?.errorRate == null ? undefined : current.errorRate * 100, '%'],
  ];
  return <div className="performance-lab">
    <div><h1>Rendimiento y estabilidad</h1>
      <p>Pruebas sintéticas exclusivamente en memoria de AegisLab. No se seleccionan proyectos ni se genera tráfico de red.</p></div>
    {!desktop ? <div className="notice" role="status">El motor de pruebas requiere la aplicación de escritorio.</div> : <>
      {error && <p className="error" role="alert">{error}</p>}
      <section className="panel performance-controls">
        <p>Perfiles disponibles: rendimiento básico, concurrencia controlada, estabilidad limitada y personalizado. Carga progresiva y recuperación ante fallos no están implementados.</p>
        <label>Perfil<select value={profile} disabled={state.running} onChange={e => setProfile(e.target.value)}>
          {profiles.map(([key, label]) => <option key={key} value={key}>{label}</option>)}
        </select></label>
        <p>{profile === 'custom'
          ? 'Perfil personalizado sintético, en memoria y sin red. Límites: 1–30 s, 1–2 tareas simultáneas y 1–10 operaciones sintéticas/s.'
          : 'Trabajo sintético en memoria; ramp y recovery no están implementados. Concurrency admite hasta 2 tareas. No se genera red; duración máx. 30 s.'}</p>
        {profile === 'custom' && <div className="performance-fields">
          {([
            ['durationSecs', 'Duración (segundos)', 1, 30],
            ['concurrency', 'Concurrencia', 1, 2],
            ['requestsPerSecond', 'Operaciones sintéticas en memoria por segundo', 1, 10],
          ] as const).map(([key, label, min, max]) => <label key={key}>{label}
            <input type="number" min={min} max={max} value={config[key]} disabled={state.running}
              onChange={e => setConfig({ ...config, [key]: clamp(Number(e.target.value) || min, min, max) })} />
          </label>)}
        </div>}
        <div className="actions">
          <button className="primary" disabled={state.running} onClick={() => void start()}><Play />Iniciar prueba</button>
          <button className="secondary error" disabled={!state.running} onClick={() => void stop()}><OctagonX />Detener</button>
        </div>
      </section>
      <div aria-live="polite" className="panel">
        <dl className="metrics">{cards.map(([label, value, unit]) => <div key={label}><dt>{label}</dt><dd>{fmt(value)}{unit}</dd></div>)}</dl>
      </div>
      {state.baseline && <p>Condiciones iniciales: CPU {fmt(state.baseline.cpuPercent ?? undefined)}%, RAM {fmt(state.baseline.memoryBytes == null ? undefined : state.baseline.memoryBytes / 1048576)} MiB; {state.baseline.processCount ?? '—'} procesos, {state.baseline.threadCount ?? '—'} hilos.</p>}
      <div className="performance-charts">
        {([
          ['CPU (%)', 'cpuPercent', '#4276df'], ['RAM (MiB)', 'memoryUsedMb', '#159477'],
          ['Latencia P95 de tarea sintética (ms)', 'p95Ms', '#bb6c23'],
        ] as const).map(([title, key, color]) => <section className="panel performance-chart" key={key}>
          <h2>{title}</h2><ResponsiveContainer width="100%" height={220}>
            <LineChart data={state.series}><CartesianGrid strokeDasharray="3 3" />
              <XAxis dataKey="elapsedMs" tickFormatter={v => `${Math.round(Number(v) / 1000)}s`} />
              <YAxis /><Tooltip /><Line type="monotone" dataKey={key} stroke={color} dot={false} isAnimationActive={false} />
            </LineChart>
          </ResponsiveContainer>
        </section>)}
      </div>
      {!state.series.length && <p className="notice" role="status">Aún no hay muestras disponibles. Inicia una prueba para ver las gráficas.</p>}
      {state.result && <section className="panel performance-result"><h2><Activity />Último resultado · v{state.result.appVersion}</h2>
        <p>{state.result.profile} · {fmt(state.result.durationMs / 1000)} s · {state.result.requests} solicitudes · {state.result.errors} errores</p>
        <p>Arranque: {state.result.startupMs == null ? '—' : `${fmt(state.result.startupMs)} ms`} · Recuperación: {state.result.recovered == null ? 'No medido' : state.result.recovered ? 'sí' : 'no'} · Detención: {state.result.stopReason || '—'}</p>
        <p>Tendencia de memoria: {state.result.leakTrendMbPerMinute || '—'} MiB/min. {state.result.leakEvidence || 'Sin evidencia suficiente para afirmar una fuga.'}</p>
      </section>}
      <section className="panel performance-result"><h2>Historial de esta sesión</h2>
        <p>Solo se conservan en memoria hasta 20 resultados de esta sesión; se pierden al reiniciar y no permiten comparación persistente entre versiones.</p>
        {history.length ? <ul>{history.slice(-10).reverse().map(r => <li key={r.id}>{r.appVersion} · {r.profile} · {fmt(r.durationMs / 1000)} s · {r.requests} solicitudes · {r.errors} errores</li>)}</ul>
          : <p>Sin resultados anteriores en esta sesión. Versión actual: v{appVersion}.</p>}
      </section>
    </>}
  </div>;
}
