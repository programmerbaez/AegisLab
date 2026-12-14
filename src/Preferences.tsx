import { useContext, useLayoutEffect, useRef, useState } from 'react';
import { ArrowRight, Check, ChevronLeft, MonitorCog, Moon, Sun } from 'lucide-react';
import { getOptionalTools, type getStorage, type OptionalTool, type Preferences } from './ipc';
import { Labels, type Label } from './labels';

export const themes = [
  ['system', 'Automático', MonitorCog], ['light', 'Claro', Sun], ['dark', 'Oscuro', Moon],
] as const;

export type StorageInfo = Awaited<ReturnType<typeof getStorage>>;
type Options = {
  prefs: Preferences;
  storage: StorageInfo | null;
  change: (next: Preferences) => void;
  busy: boolean;
};

export function Recovery({ storage, language }: { storage: StorageInfo | null; language: Preferences['language'] }) {
  const t = useContext(Labels);
  if (!storage?.recovery) return null;
  return <div role="alert" className="panel p-4 error">
    <strong>{t('Aviso de recuperación')}: </strong>
    {language === 'es' ? storage.recovery : t('Se recuperaron datos locales o hubo un problema con la copia anterior. Revisa tus datos y crea una copia nueva.')}
  </div>;
}

function Language({ prefs, change, busy }: Options) {
  const t = useContext(Labels);
  return <div className="flex flex-wrap gap-2" role="group" aria-label={t('Idioma')}>
    {(['es', 'en'] as const).map(language =>
      <button key={language} lang={language} className="secondary" disabled={busy}
        aria-pressed={language === prefs.language} onClick={() => change({ ...prefs, language })}>
        {language === 'es' ? 'Español' : 'English'}{language === prefs.language && <Check />}
      </button>)}
  </div>;
}

const sections = ['Apariencia', 'Directorio de copias', 'Límites de recursos', 'Componentes opcionales'] as const;
type Section = typeof sections[number];

function Fields({ section, prefs, storage, busy, change, wizard }: Options & { section: Section; wizard?: boolean }) {
  const t = useContext(Labels);
  switch (section) {
    case 'Apariencia':
      return <>
        <p>{t('El modo automático sigue el tema del sistema.')}</p>
        <div className="flex flex-wrap gap-2" role="group" aria-label={t('Tema')}>
          {themes.map(([theme, label, Icon]) => <button className="secondary" key={theme}
            aria-pressed={theme === prefs.theme} disabled={busy} onClick={() => change({ ...prefs, theme })}>
            <Icon />{t(label)}{theme === prefs.theme && <Check />}
          </button>)}
        </div>
      </>;
    case 'Directorio de copias':
      return storage && <>
        <p>{t('Al crear una copia, se guarda primero en local. La base de datos y las preferencias permanecen en su ubicación original.')}</p>
        <p className="font-mono text-sm">{storage.local}</p>
        {storage.documents ? <>
          <p>{t('El sistema podría sincronizar la segunda copia de Documentos con la nube.')}</p>
          <p className="font-mono text-sm">{storage.documents}</p>
        </> : <p>{t('Documentos')} · {t('No disponible')}</p>}
        <div className="flex flex-wrap gap-2" role="group" aria-label={t(section)}>
          {(['local', 'documents'] as const).map(location => <button className="secondary" key={location}
            aria-pressed={prefs.storage === location} disabled={busy || !storage[location]} onClick={() => change({ ...prefs, storage: location })}>
            {t(location === 'local' ? 'Solo local' : 'Local y Documentos')}{prefs.storage === location && <Check />}
          </button>)}
        </div>
      </>;
    case 'Límites de recursos':
      return <>
        <p>{t('Los planes usan estos valores para seleccionar motores. No limitan el consumo del sistema.')}</p>
        <form id="limits" className="flex flex-wrap items-end gap-4" key={`${prefs.cpuPercent}-${prefs.memoryMb}`}
          onSubmit={event => {
            event.preventDefault();
            const values = new FormData(event.currentTarget);
            change({ ...prefs, cpuPercent: Number(values.get('cpu')), memoryMb: Number(values.get('memory')) });
          }}>
          <label>CPU (%)<input name="cpu" type="number" min={10} max={100} required defaultValue={prefs.cpuPercent} /></label>
          <label>{t('Memoria (MiB)')}<input name="memory" type="number" min={256} max={65536} required defaultValue={prefs.memoryMb} /></label>
          {!wizard && <button className="secondary" disabled={busy}>{t('Guardar límites')}</button>}
        </form>
      </>;
    case 'Componentes opcionales':
      return <>
        {storage && <label className="flex items-start gap-2">
          <input type="checkbox" checked={prefs.autoBackup} disabled={busy}
            onChange={e => change({ ...prefs, autoBackup: e.target.checked })} />
          {t('Crear copias al cerrar la aplicación normalmente')}
        </label>}
        <OptionalTools />
      </>;
  }
}

function OptionalTools() {
  const t = useContext(Labels);
  const [tools, setTools] = useState<OptionalTool[]>([]);
  useLayoutEffect(() => { void getOptionalTools().then(setTools).catch(() => setTools([])); }, []);
  return <>
    <p>{t('Solo se comprueba la existencia en rutas de instalación conocidas. No se buscan en PATH, no se ejecutan ni se instalan herramientas. La versión no se verifica. La ejecución externa sigue bloqueada hasta verificar el sandbox nativo (Fase 06).')}</p>
    <ul className="grid gap-2">
      {tools.map(tool => <li key={tool.id}>
        <strong>{tool.name}</strong> · {tool.purpose} · {t(tool.status === 'detected' ? 'Detectado; versión no verificada' : 'Pendiente')}
      </li>)}
    </ul>
    <p>{t('Controles de instalación, configuración y ejecución no disponibles.')}</p>
  </>;
}

const steps = ['Bienvenido a', 'Términos de uso y privacidad', ...sections, 'Todo listo'] as const;
export function Setup(options: Options & { error: Label | null }) {
  const t = useContext(Labels);
  const [index, setIndex] = useState(0);
  const [accepted, setAccepted] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => { heading.current?.focus(); }, [index]);
  const step = steps[index];
  const { prefs, busy, storage, change, error } = options;
  const next = () => setIndex(index + 1);
  return <main className="setup">
    <div className="grid gap-4">
      <Recovery storage={storage} language={prefs.language} />
      <section className="panel">
        <div className="hero">
          <div className="art" aria-hidden="true" />
          <div className="relative">
            <strong>{t('Configuración inicial')} · {t('Paso')} {index + 1} {t('de')} {steps.length}</strong>
            <h1 className="mt-2" tabIndex={-1} ref={heading}>
              {t(step)}{index === 0 && <span> AegisLab</span>}
            </h1>
          </div>
        </div>
        <div className="preferences">
          {step === 'Bienvenido a' ? <>
            <p>{t('Tu espacio local para la seguridad y fiabilidad del software.')} {t('Funciona sin conexión. No necesitas cuentas ni claves.')}</p>
            <h2>{t('Idioma')}</h2><Language {...options} />
          </> : step === 'Términos de uso y privacidad' ? <>
            <p>{t('Usa AegisLab solo con proyectos locales para los que tengas autorización.')}</p>
            <p>{t('Al seleccionar un proyecto, AegisLab leerá sus archivos locales automáticamente para detectar tecnologías.')}</p>
            <p>{t('Las preferencias, los nombres, las rutas y la caché de detección se guardan en este equipo. No se envía telemetría.')}</p>
            <label className="flex gap-2 items-start">
              <input type="checkbox" checked={accepted} required onChange={e => setAccepted(e.target.checked)} />
              {t('Acepto los términos de uso y la política de privacidad.')}
            </label>
          </> : step === 'Todo listo' ? <>
            <p>{t('Puedes cambiar estas preferencias en Configuración.')}</p>
            <strong>{t(prefs.storage === 'local' ? 'Solo local' : 'Local y Documentos')} · CPU {prefs.cpuPercent}% · {prefs.memoryMb} MiB</strong>
            {error && <p className="error" role="alert">{t(error)}</p>}
          </> : <Fields {...options} section={step} wizard change={value => {
            change(value);
            if (step === 'Límites de recursos') next();
          }} />}
        </div>
        <div className="actions">
          {index > 0 && <button className="secondary" disabled={busy} onClick={() => setIndex(index - 1)}>
            <ChevronLeft />{t('Atrás')}
          </button>}
          {step === 'Todo listo' ?
            <button className="primary" disabled={busy || !accepted} onClick={() => change({ ...prefs, setupComplete: true })}>
              {t(busy ? 'Guardando…' : 'Finalizar')}<Check />
            </button> :
            <button key={step} className="primary" disabled={index === 1 && !accepted}
              type={step === 'Límites de recursos' ? 'submit' : 'button'}
              form={step === 'Límites de recursos' ? 'limits' : undefined}
              onClick={step === 'Límites de recursos' ? undefined : next}>{t('Continuar')}<ArrowRight /></button>}
        </div>
      </section>
    </div>
  </main>;
}

const operations = ['Exportar JSON', 'Importar JSON', 'Restaurar predeterminados', 'Crear copia', 'Limpiar caché'] as const;
export type Operation = typeof operations[number];

export function SettingsPanel(options: Options & { open: (action: Operation, source: HTMLElement) => void }) {
  const t = useContext(Labels);
  return <>
    {!options.storage && <p>{t('Cambios solo para esta sesión. Las copias y el mantenimiento requieren la aplicación de escritorio.')}</p>}
    <section className="panel preferences">
      <h2>{t('Idioma')}</h2><Language {...options} />
    </section>
    {sections.map(section => (options.storage || section !== 'Directorio de copias') &&
      <section className="panel preferences" key={section}>
        <h2>{t(section)}</h2><Fields {...options} section={section} />
      </section>)}
    {options.storage && <section className="panel preferences">
      <h2>{t('Datos y mantenimiento')}</h2>
      <div className="flex flex-wrap gap-2">
        {operations.map(operation => <button key={operation} className="secondary" disabled={options.busy}
          onClick={e => options.open(operation, e.currentTarget)}>{t(operation)}</button>)}
      </div>
    </section>}
  </>;
}
