import { useContext, useState } from 'react';
import type { AuthConfig, Outcome } from './ipc';
import { Labels, type Label } from './labels';

export const authScope = 'Simulación en memoria con tres cuentas ficticias. No prueba la aplicación real, no usa credenciales ni accede a la red.';
export const authDefaults: AuthConfig = {
  fixture: 'correct',
  accounts: [{ role: 'reader', org: 1 }, { role: 'editor', org: 1 }, { role: 'admin', org: 2 }],
  permissions: [
    { own: [false, true, false, false], peer: [false, false, false, false], admin: false },
    { own: [true, true, true, true], peer: [false, false, false, false], admin: false },
    { own: [true, true, true, true], peer: [true, true, true, true], admin: true },
  ],
};
export const validOrgs = ({ accounts }: AuthConfig) => accounts.some(account => account.org !== accounts[0].org);
const roles = ['reader', 'editor', 'admin'] as const;
const actions = ['create', 'read', 'update', 'delete'] as const;
const names: Record<string, Label> = {
  reader: 'Lector', editor: 'Editor', admin: 'Administrador',
  create: 'Crear', read: 'Leer', update: 'Modificar', delete: 'Eliminar', access: 'Acceder',
};

export function AuthLab({ config, onChange }: { config: AuthConfig; onChange?: (value: AuthConfig) => void }) {
  const t = useContext(Labels);
  const { fixture, accounts, permissions } = config;
  function updateAccount(index: number, change: Partial<AuthConfig['accounts'][number]>) {
    onChange?.({ ...config, accounts: accounts.map((account, i) => i === index ? { ...account, ...change } : account) });
  }
  function updatePermissions(index: number, change: Partial<AuthConfig['permissions'][number]>) {
    onChange?.({ ...config, permissions: permissions.map((row, i) => i === index ? { ...row, ...change } : row) });
  }
  return <div className="grid gap-3 my-3 min-w-0">
    {onChange ? <label>{t('Escenario simulado')}
      <select value={fixture} onChange={e => onChange({ ...config, fixture: e.target.value as AuthConfig['fixture'] })}>
        <option value="correct">{t('Correcto')}</option>
        <option value="incorrect">{t('Incorrecto')}</option>
      </select>
    </label> : <strong>{t('Escenario simulado')}: {t(fixture === 'correct' ? 'Correcto' : 'Incorrecto')}</strong>}
    <div className="auth-accounts">
      {accounts.map(({ role, org }, i) => <div key={i} className="grid gap-2">
        <strong>U{i + 1}</strong>
        {onChange ? <>
          <label>{t('Rol')}
            <select aria-label={`U${i + 1} · ${t('Rol')}`} value={role}
              onChange={e => updateAccount(i, { role: e.target.value as typeof role })}>
              {roles.map(id => <option value={id} key={id}>{t(names[id])}</option>)}
            </select>
          </label>
          <label>{t('Organización')}
            <select aria-label={`U${i + 1} · ${t('Organización')}`} value={org}
              onChange={e => updateAccount(i, { org: e.target.value === '1' ? 1 : 2 })}>
              <option>1</option><option>2</option>
            </select>
          </label>
        </> : <span>{t(names[role])} · {t('Organización')} {org}</span>}
      </div>)}
    </div>
    {!validOrgs(config) && <p role="alert" className="error">{t('Asigna al menos una cuenta a cada organización.')}</p>}
    <div>
      <strong>{t('Permisos esperados')}</strong>
      <p>{t('Cada cuenta es propietaria de un registro. U1, U2 y U3 identifican a sus propietarios en la matriz de 39 filas.')}</p>
      <p>{t('Se espera que se deniegue todo acceso entre organizaciones. Los permisos esperados no cambian la política del escenario simulado.')}</p>
    </div>
    <div className="auth-table" tabIndex={0}>
      <table aria-label={t('Permisos esperados')}>
        <thead><tr><th>{t('Rol')}</th><th>{t('Registro propio')}</th><th>{t('Otros de la misma organización')}</th><th>{t('Administración')}</th></tr></thead>
        <tbody>{permissions.map((row, i) => <tr key={roles[i]}>
          <th scope="row">{t(names[roles[i]])}</th>
          {(['own', 'peer'] as const).map(group => <td key={group}>
            {onChange ? <div className="auth-actions">{actions.map((action, j) =>
              <label className="flex gap-2" key={action}>
                <input type="checkbox" checked={row[group][j]}
                  aria-label={`${t(names[roles[i]])} · ${t(group === 'own' ? 'Registro propio' : 'Otros de la misma organización')} · ${t(names[action])}`}
                  onChange={() => updatePermissions(i, { [group]: row[group].map((allowed, k) => j === k ? !allowed : allowed) })} />
                {t(names[action])}
              </label>)}</div>
              : actions.filter((_, j) => row[group][j]).map(action => t(names[action])).join(', ') || t('Ninguno')}
          </td>)}
          <td>{onChange ? <label className="flex gap-2">
            <input type="checkbox" checked={row.admin} aria-label={`${t(names[roles[i]])} · ${t('Administración')}`}
              onChange={() => updatePermissions(i, { admin: !row.admin })} />
            {t('Acceder')}
          </label> : t(row.admin ? 'Permitido' : 'Denegado')}</td>
        </tr>)}</tbody>
      </table>
    </div>
  </div>;
}

export function AuthMatrix({ rows }: { rows: NonNullable<Outcome['matrix']> }) {
  const t = useContext(Labels);
  const [onlyFailed, setOnlyFailed] = useState(false);
  const failures = rows.filter(row => row.expected !== row.observed);
  return <details className="notice mb-3">
    <summary>{t('Matriz de acceso')} ({rows.length}) · {t('Diferencias')}: {failures.length}</summary>
    <p className="my-2">{t('Cada cuenta es propietaria de un registro. U1, U2 y U3 identifican a sus propietarios en la matriz de 39 filas.')}</p>
    {!!failures.length && <label className="flex gap-2 mb-2">
      <input type="checkbox" checked={onlyFailed} onChange={e => setOnlyFailed(e.target.checked)} />
      {t('Mostrar solo diferencias')}
    </label>}
    <div className="auth-table" tabIndex={0}>
      <table aria-label={t('Matriz de acceso')}>
        <thead><tr><th>{t('Cuenta')}</th><th>{t('Rol')}</th><th>{t('Destino')}</th><th>{t('Acción')}</th><th>{t('Esperado')}</th><th>{t('Observado')}</th></tr></thead>
        <tbody>{(onlyFailed && failures.length ? failures : rows).map(row =>
          <tr key={`${row.user}-${row.target}-${row.action}`}>
            <th scope="row">U{row.user}</th><td>{t(names[row.role])}</td>
            <td>{row.target === 'admin' ? t('Administración') : row.target}</td><td>{t(names[row.action])}</td>
            <td>{t(row.expected ? 'Permitido' : 'Denegado')}</td>
            <td className={row.expected !== row.observed ? 'error font-bold' : undefined}>{t(row.observed ? 'Permitido' : 'Denegado')}</td>
          </tr>)}</tbody>
      </table>
    </div>
  </details>;
}
