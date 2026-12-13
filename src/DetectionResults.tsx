import { useContext } from 'react';
import { Boxes, FileText, GitBranch, Radar } from 'lucide-react';
import type { Detection, Preferences } from './ipc';
import { Labels, type Label } from './labels';

export function DetectionResults({ result, language }: { result: Detection; language: Preferences['language'] }) {
  const t = useContext(Labels);
  const number = new Intl.NumberFormat(language);
  const absent = t('Sin datos');
  const metrics: [Label, number][] = [
    ['Archivos incluidos', result.fileCount], ['Bytes incluidos', result.totalBytes],
    ['Archivos relevantes', result.relevantFiles], ['Archivos desde caché', result.reused],
    ['Incidencias u omisiones', result.skipped],
  ];
  const groups: [Label, string[]][] = [
    ['Lenguajes', result.languages], ['Gestores de paquetes', result.managers],
    ['Bases de datos', result.databases], ['Servicios', result.services], ['Pruebas', result.tests],
    ['Manifiestos', result.manifests], ['Archivos de bloqueo', result.lockfiles],
    ['Archivos de configuración', result.configs], ['Carpetas', result.folders],
  ];
  return <>
    <section className="panel">
      <h2 className="panel-title"><Radar />{t('Alcance de la detección')}</h2>
      <dl className="metrics">{metrics.map(([label, value]) =>
        <div key={label}><dt>{t(label)}</dt><dd>{number.format(value)}</dd></div>)}</dl>
      {result.limited && <p className="error px-5 pb-4">{t('Resultados parciales. Se alcanzó un límite o no se pudieron aplicar todas las exclusiones.')}</p>}
      {result.fileCount === 0 && <p className="px-5 pb-4">{t('No se incluyeron archivos. Revisa las exclusiones y los permisos.')}</p>}
    </section>
    <section className="panel">
      <h2 className="panel-title"><Boxes />{t('Tecnologías y evidencias')}</h2>
      <div className="technology-grid">
        {[true, false].map(confirmed => {
          const items = result.technologies.filter(item => item.confirmed === confirmed);
          return <div key={String(confirmed)}>
            <h3>{t(confirmed ? 'Confirmadas' : 'Probables')} · {items.length}</h3>
            {items.length ? items.map(({ name, evidence }) => <div className="mt-3" key={name}>
              <strong>{name}</strong>
              {evidence.length ? <ul className="evidence">{evidence.map((item, i) => <li key={i}>{item}</li>)}</ul>
                : <p>{t('Sin evidencia disponible')}</p>}
            </div>) : <p>{absent}</p>}
          </div>;
        })}
      </div>
    </section>
    <div className="overview items-start">
      <section className="panel inventory">
        <h2 className="panel-title"><FileText />{t('Inventario del proyecto')}</h2>
        {groups.map(([label, values]) => values.length ? <details key={label} open={label === 'Lenguajes'}>
          <summary>{t(label)} · {values.length}</summary>
          <ul className="evidence">{values.map((item, i) => <li key={i}>{item}</li>)}</ul>
        </details> : <p key={label}>{t(label)} · {absent}</p>)}
      </section>
      <section className="panel">
        <h2 className="panel-title"><GitBranch />{t('Repositorio')}</h2>
        <dl className="preferences">
          <div><dt>Git</dt><dd>{t(result.git ? 'Detectado' : 'No detectado')}</dd></div>
          <div><dt>{t('Rama')}</dt><dd className="font-mono">{result.branch || absent}</dd></div>
          <div><dt>Commit</dt><dd className="font-mono">{result.commit || absent}</dd></div>
          <div><dt>Monorepo</dt><dd>{t(result.monorepo ? 'Detectado' : 'No detectado')}</dd></div>
        </dl>
      </section>
    </div>
  </>;
}
