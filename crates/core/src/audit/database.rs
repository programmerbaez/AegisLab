//! Solo metadatos sin nombres ni filas. El laboratorio no consume el esquema importado.
mod sqlite;

use super::{CheckStatus, Context, Engine, Inventory, Profile, Report, Scanner};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub(super) struct Audit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Dialect {
    Sqlite,
    Postgresql,
    Mysql,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabasePlan {
    engine: Dialect,
    lab: bool,
    tables: usize,
    #[serde(skip)]
    schema: Option<Arc<Schema>>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Schema {
    engine: Dialect,
    tables: Vec<Table>,
    foreign_keys_enabled: Option<bool>,
    superuser: Option<bool>,
    tls: Option<bool>,
    strict_mode: Option<bool>,
    durable: Option<bool>,
    backup: Option<bool>,
    restore_tested: Option<bool>,
    integrity_ok: Option<bool>,
    atomic_writes: Option<bool>,
    schema_version: Option<u32>,
    migration_version: Option<u32>,
    full_scans: Option<u32>,
    lock_waits: Option<u32>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Table {
    columns: Vec<Column>,
    primary_key: Vec<usize>,
    unique: Vec<Vec<usize>>,
    indexes: Vec<Vec<usize>>,
    foreign_keys: Vec<ForeignKey>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Column {
    #[serde(rename = "type")]
    kind: Kind,
    nullable: bool,
    required: Option<bool>,
    sensitive: Option<bool>,
    public_read: Option<bool>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Integer,
    Text,
    Real,
    Blob,
    Boolean,
    Date,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct ForeignKey {
    columns: Vec<usize>,
    target: usize,
    references: Vec<usize>,
}

impl Table {
    fn valid_key(&self, key: &[usize]) -> bool {
        (1..=32).contains(&key.len())
            && key
                .iter()
                .enumerate()
                .all(|(i, n)| *n < self.columns.len() && !key[..i].contains(n))
    }

    fn valid(&self, tables: &[Table]) -> bool {
        (1..=32).contains(&self.columns.len())
            && (self.primary_key.is_empty() || self.valid_key(&self.primary_key))
            && self.indexes.len() <= 32
            && self.unique.len() <= 32
            && self.foreign_keys.len() <= 32
            && self
                .indexes
                .iter()
                .chain(&self.unique)
                .all(|k| self.valid_key(k))
            && self.foreign_keys.iter().all(|fk| {
                self.valid_key(&fk.columns)
                    && fk.columns.len() == fk.references.len()
                    && tables
                        .get(fk.target)
                        .is_some_and(|t| t.valid_key(&fk.references))
            })
    }
}

impl DatabasePlan {
    pub(super) fn parse(raw: Option<&str>, lab: bool) -> Result<Self, &'static str> {
        const INVALID: &str = "Metadatos de base de datos no válidos";
        match (raw, lab) {
            (None, true) => Ok(Self {
                engine: Dialect::Sqlite,
                lab,
                tables: 0,
                schema: None,
            }),
            (Some(raw), false) if raw.len() <= 128 * 1024 => {
                let schema: Schema = serde_json::from_str(raw).map_err(|_| INVALID)?;
                if !(1..=32).contains(&schema.tables.len())
                    || !schema.tables.iter().all(|t| t.valid(&schema.tables))
                {
                    return Err(INVALID);
                }
                Ok(Self {
                    engine: schema.engine,
                    lab,
                    tables: schema.tables.len(),
                    schema: Some(Arc::new(schema)),
                })
            }
            _ => Err(INVALID),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DbCheck {
    pub category: String,
    pub name: String,
    pub status: CheckStatus,
    pub evidence: String,
    pub recommendation: String,
}

fn check(
    category: &str,
    name: &str,
    passed: Option<bool>,
    evidence: &str,
    recommendation: &str,
) -> DbCheck {
    DbCheck {
        category: category.into(),
        name: name.into(),
        status: match passed {
            None => CheckStatus::Blocked,
            Some(true) => CheckStatus::Passed,
            Some(false) => CheckStatus::Failed,
        },
        evidence: if passed.is_none() && evidence.is_empty() {
            "Sin evidencia".into()
        } else {
            evidence.into()
        },
        recommendation: recommendation.into(),
    }
}

fn flag(category: &str, name: &str, value: Option<bool>, recommendation: &str) -> DbCheck {
    check(
        category,
        name,
        value,
        match value {
            Some(true) => "Cumplimiento declarado",
            Some(false) => "Incumplimiento declarado",
            None => "Sin dato declarado",
        },
        recommendation,
    )
}

trait Adapter {
    fn review(&self, s: &Schema, out: &mut Vec<DbCheck>);
}

struct Sqlite;
struct Postgres;
struct Mysql;

impl Adapter for Sqlite {
    fn review(&self, s: &Schema, out: &mut Vec<DbCheck>) {
        out.push(flag(
            "Integridad",
            "Claves foráneas activas",
            s.foreign_keys_enabled,
            "Verificar foreign_keys en cada conexión SQLite.",
        ));
    }
}

fn server_policy(s: &Schema, out: &mut Vec<DbCheck>, privileges: &str) {
    out.push(flag(
        "Seguridad",
        "Rol sin privilegios administrativos",
        s.superuser.map(|v| !v),
        privileges,
    ));
    out.push(flag(
        "Seguridad",
        "Transporte cifrado",
        s.tls,
        "Comprobar TLS y la validación del certificado en conexiones de red.",
    ));
}

impl Adapter for Postgres {
    fn review(&self, s: &Schema, out: &mut Vec<DbCheck>) {
        server_policy(
            s,
            out,
            "Confirmar que el rol de aplicación no tiene SUPERUSER ni lo hereda por cambio de rol.",
        );
        out.push(flag("Integridad","Restricciones referenciales activas",s.foreign_keys_enabled,"Comprobar la validación de restricciones y los disparadores referenciales de PostgreSQL."));
    }
}

impl Adapter for Mysql {
    fn review(&self, s: &Schema, out: &mut Vec<DbCheck>) {
        server_policy(
            s,
            out,
            "Revisar los privilegios globales del usuario MySQL y limitarlo a su esquema.",
        );
        out.push(flag(
            "Integridad",
            "Modo estricto",
            s.strict_mode,
            "Comprobar STRICT_TRANS_TABLES o STRICT_ALL_TABLES en la sesión.",
        ));
        out.push(flag(
            "Integridad",
            "Claves foráneas activas",
            s.foreign_keys_enabled,
            "Verificar foreign_key_checks y el soporte del motor de almacenamiento.",
        ));
    }
}

// Un incumplimiento conocido prevalece sobre las columnas sin clasificar.
fn all_known(values: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    let mut result = Some(true);
    for value in values {
        match value {
            Some(false) => return Some(false),
            None => result = None,
            Some(true) => {}
        }
    }
    result
}

impl Schema {
    fn review_table(&self, i: usize, t: &Table, out: &mut Vec<DbCheck>) {
        let mut add = |category: &str, name: &str, ok: Option<bool>, tip: &str| {
            out.push(check(
                category,
                &format!("T{i} · {name}"),
                ok,
                &format!(
                    "{} columnas · PK {:?} · {} FK · {} índices · {} UNIQUE",
                    t.columns.len(),
                    t.primary_key,
                    t.foreign_keys.len(),
                    t.indexes.len(),
                    t.unique.len()
                ),
                tip,
            ))
        };
        let valid_pk =
            !t.primary_key.is_empty() && t.primary_key.iter().all(|&k| !t.columns[k].nullable);
        add(
            "Integridad", "Clave primaria no nula", Some(valid_pk),
            "Contrastar la clave con el modelo y comprobar que todos sus componentes sean no nulos.",
        );
        let missing: Vec<_> = t
            .columns
            .iter()
            .enumerate()
            .filter_map(|(n, c)| (c.nullable && c.required == Some(true)).then_some(n))
            .collect();
        let exposed: Vec<_> = t
            .columns
            .iter()
            .enumerate()
            .filter_map(|(n, c)| {
                (c.sensitive == Some(true) && c.public_read == Some(true)).then_some(n)
            })
            .collect();
        add(
            "Integridad",
            &format!("Campos obligatorios · anulables en conflicto: {missing:?}"),
            all_known(t.columns.iter().map(|c| {
                if c.nullable {
                    c.required.map(|v| !v)
                } else {
                    Some(true)
                }
            })),
            "Comparar las columnas obligatorias del modelo con las restricciones NOT NULL.",
        );
        add(
            "Seguridad",
            &format!("Datos sensibles · columnas públicas: {exposed:?}"),
            all_known(
                t.columns
                    .iter()
                    .map(|c| match (c.sensitive, c.public_read) {
                        (Some(false), _) | (_, Some(false)) => Some(true),
                        (Some(true), Some(true)) => Some(false),
                        _ => None,
                    }),
            ),
            "Verificar clasificación y permisos efectivos por columna y en las vistas públicas.",
        );
        let duplicates: Vec<_> = t
            .indexes
            .iter()
            .enumerate()
            .filter_map(|(j, k)| {
                (k == &t.primary_key || t.unique.contains(k) || t.indexes[..j].contains(k))
                    .then_some(j)
            })
            .collect();
        add(
            "Rendimiento", &format!("Índices con las mismas columnas: {duplicates:?}"),
            Some(duplicates.is_empty()),
            "Comparar orden, filtros, intercalación y uso de los índices coincidentes antes de proponer cambios.",
        );
        for (j, fk) in t.foreign_keys.iter().enumerate() {
            let parent = &self.tables[fk.target];
            let consistent = (parent.primary_key == fk.references
                || parent.unique.contains(&fk.references))
                && fk
                    .columns
                    .iter()
                    .zip(&fk.references)
                    .all(|(&a, &b)| t.columns[a].kind == parent.columns[b].kind);
            add(
                "Integridad",
                &format!("FK{j} {:?} → T{} {:?} · tipos y unicidad",fk.columns,fk.target,fk.references),
                Some(consistent),
                "Revisar tipos y orden de la clave de destino; debe corresponder a una PK o UNIQUE.",
            );
            let covered = t.primary_key.starts_with(&fk.columns)
                || t.indexes
                    .iter()
                    .chain(&t.unique)
                    .any(|k| k.starts_with(&fk.columns));
            add(
                "Rendimiento",&format!("FK{j} · índice de origen"),Some(covered),
                "Contrastar el plan de unión con un índice cuyo prefijo coincida con la clave foránea.",
            );
        }
    }

    fn review(&self, ctx: &Context<'_>) -> Result<Vec<DbCheck>, &'static str> {
        let adapter: &dyn Adapter = match self.engine {
            Dialect::Sqlite => &Sqlite,
            Dialect::Postgresql => &Postgres,
            Dialect::Mysql => &Mysql,
        };
        let mut out = Vec::new();
        adapter.review(self, &mut out);
        out.extend([
            flag("Integridad","Transacciones atómicas",self.atomic_writes,"Verificar en una copia sintética que un fallo intermedio revierte la operación completa."),
            flag("Recuperación","Escrituras duraderas",self.durable,"Verificar sincronización del diario y persistencia al confirmar una transacción."),
            flag("Recuperación","Respaldo consistente",self.backup,"Contrastar la política con la última copia verificable. En SQLite con WAL usar la API de respaldo, no copiar solo el archivo principal."),
            flag("Recuperación","Restauración comprobada",self.restore_tested,"Repetir la restauración en un entorno aislado con datos sintéticos y comprobar la integridad."),
            flag("Integridad","Integridad física declarada",self.integrity_ok,"Solicitar el resultado del último control de integridad; no inferirlo del esquema."),
            check("Integridad","Migraciones aplicadas",self.schema_version.zip(self.migration_version).map(|(a,b)|a==b),
                &format!("Esquema: {} · migración esperada: {}",count(self.schema_version),count(self.migration_version)),
                "Contrastar las versiones con el historial validado de migraciones."),
            check("Rendimiento","Recorridos completos",self.full_scans.map(|n|n==0),&count(self.full_scans),
                "Revisar los planes de las consultas frecuentes. Un recorrido completo puede ser apropiado en tablas pequeñas."),
            check("Rendimiento","Esperas por bloqueo",self.lock_waits.map(|n|n==0),&count(self.lock_waits),
                "Comparar la duración de las transacciones y las esperas durante la misma ventana de observación."),
        ]);
        for (i, t) in self.tables.iter().enumerate() {
            crate::budget::checkpoint(ctx.cancel).map_err(|_| "resources")?;
            self.review_table(i, t, &mut out);
        }
        Ok(out)
    }
}

fn count(n: Option<u32>) -> String {
    n.map_or_else(|| "Sin dato".into(), |v| v.to_string())
}

impl Scanner for Audit {
    fn descriptor(&self) -> Engine {
        Engine {
            id: "database".into(),
            capabilities: vec!["database".into()],
            parameters: vec![],
            timeout_ms: 3000,
            ..Inventory.descriptor()
        }
    }

    fn run(&self, ctx: Context<'_>) -> Result<Report, &'static str> {
        let plan = ctx.plan.database.as_ref().ok_or("scope")?;
        if ctx.plan.profile != Profile::Custom
            || ctx.plan.concurrency != 1
            || !ctx.plan.engines.contains(&self.descriptor())
        {
            return Err("scope");
        }
        crate::budget::checkpoint(ctx.cancel).map_err(|_| "resources")?;
        let database_checks = match (plan.lab, &plan.schema) {
            (false, Some(schema)) => schema.review(&ctx)?,
            (true, None) if plan.engine == Dialect::Sqlite => {
                sqlite::lab(ctx.cancel, ctx.scope.path())?
            }
            _ => return Err("scope"),
        };
        let total = |status| {
            database_checks
                .iter()
                .filter(|c| c.status == status)
                .count() as u64
        };
        let passed = total(CheckStatus::Passed);
        let blocked = total(CheckStatus::Blocked);
        Ok(Report {
            metrics: [
                ("passed".into(), passed),
                ("failed".into(), total(CheckStatus::Failed)),
                ("blocked".into(), blocked),
            ]
            .into(),
            database_checks,
            passed: passed as u32,
            partial: blocked > 0,
            ..Report::default()
        })
    }
}
