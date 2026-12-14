# Almacenamiento local

## Metadatos de auditoría · Fase 13

La base interna de AegisLab no es un objetivo de auditoría. Las plantillas de **Bases de datos** describen un esquema ajeno sin filas, nombres ni conexión. No uses copias de archivos `.db`, WAL, volcados SQL ni credenciales como entrada. El JSON es un formato propio; no se infieren metadatos de registros privados.

- `engine`: `sqlite`, `postgresql` o `mysql`. `tables`: de 1 a 32 tablas. Las referencias de tablas y columnas empiezan en cero y conservan el orden de la plantilla. Por ejemplo, `T1` es la segunda tabla.
- Cada tabla contiene `columns`, `primaryKey`, `unique`, `indexes` y `foreignKeys`. Una clave es una lista ordenada de posiciones de columnas sin repeticiones; `primaryKey: []` indica ausencia de PK. `unique` e `indexes` son listas de claves. Una FK `{"columns":[1],"target":0,"references":[0]}` relaciona la segunda columna local con la primera de T0. Se rechazan posiciones inexistentes y claves con longitudes incompatibles.
- Cada columna declara `type` (`integer`, `real`, `text`, `blob`, `boolean` o `date`) y `nullable`. `required` es la obligatoriedad esperada por el modelo. `sensitive` y `publicRead` indican clasificación y acceso efectivo. Estos tres indicadores son opcionales.
- En la raíz, `schemaVersion` y `migrationVersion` son la versión observada y la esperada. `fullScans` y `lockWaits` son contadores en una misma ventana. Los cuatro son enteros no negativos de 32 bits. Los indicadores booleanos `foreignKeysEnabled`, `atomicWrites`, `durable`, `integrityOk`, `backup` y `restoreTested` describen la aplicación de restricciones, atomicidad, durabilidad, último control físico, respaldo consistente y restauración ensayada. PostgreSQL y MySQL añaden `superuser` y `tls`; MySQL también `strictMode`. Omite un indicador desconocido en lugar de copiar el valor de ejemplo.

Los informes muestran observaciones y recomendaciones, no consultan ni reparan bases. La revisión estructural no encuentra filas huérfanas, no ejecuta migraciones ni reproduce la carga de producción. Los resultados del laboratorio corresponden exclusivamente a la base sintética.

## Ubicaciones

Tauri resuelve las rutas con el identificador `com.programmerbaez.aegislab` (ID). No se aceptan rutas de escritura desde el frontend.

| Contenido | macOS | Windows |
| --- | --- | --- |
| Base y recuperación | `~/Library/Application Support/ID` | `%APPDATA%\ID` |
| Caché descartable | `~/Library/Caches/ID/aegislab-cache` | `%LOCALAPPDATA%\ID\aegislab-cache` |
| Logs | `~/Library/Logs/ID/aegislab-logs` | `%LOCALAPPDATA%\ID\logs\aegislab-logs` |
| Temporales | Directorio temporal del sistema, carpeta única `aegislab-*` por sesión | Igual |

El asistente permite elegir entre almacenamiento local y local más una segunda copia en `Documentos/AegisLab Backups` (carpeta Documentos resuelta por el SO). No mueve la base activa. Documentos podría sincronizarse fuera del equipo; la aplicación no realiza transferencias. Desactivar esa opción no borra copias anteriores.

## Esquema SQLite

`aegislab.sqlite3` usa `PRAGMA user_version`. La apertura activa claves foráneas, desactiva `trusted_schema` y espera hasta 3 s por bloqueos. Una transacción inmediata comprueba integridad, aplica las migraciones pendientes en orden, valida el esquema, referencias y preferencias, y confirma todo o revierte. No se baja de versión.

- **0 → 1**: preferencias de la fase 02. Sin fila se aplican los valores iniciales.
- **1 → 2**: conserva el tema del JSON anterior, completa los demás valores y añade seis tablas. Los registros en memoria de la fase 02 no existían en disco.
- **2 → 3**: añade el identificador público único y el JSON del trabajo sin cambiar las claves internas. Las auditorías anteriores conservan sus relaciones y ambos campos nulos; no se interpretan como trabajos. Al restaurar una copia antigua se migra el temporal, no el archivo de respaldo.

Todas las tablas tienen `id INTEGER PRIMARY KEY`. Los campos son obligatorios salvo donde se indica `?`. Definición ejecutable: `crates/core/src/database.rs`.

| Tabla | Campos adicionales |
| --- | --- |
| `preferences` | `id=1`, `value TEXT` (JSON validado) |
| `projects` | ID autoincremental, `name TEXT`, `path TEXT`, `path_key TEXT UNIQUE` (normalización léxica, sin resolver archivos) |
| `engines` | `name TEXT UNIQUE`, `version TEXT?` |
| `audits` | `project_id INTEGER → projects`, `engine_id INTEGER? → engines`, `status TEXT`, `started_at TEXT` (UTC por defecto), `finished_at TEXT?`, `public_id TEXT? UNIQUE`, `job_json TEXT?` |
| `findings` | `audit_id INTEGER → audits`, `title TEXT`, `severity TEXT` |
| `evidence` | `finding_id INTEGER → findings`, `description TEXT` |
| `metrics` | `audit_id INTEGER → audits`, `name TEXT`, `value REAL` |

Las relaciones usan `ON DELETE CASCADE`, salvo motor → auditoría (`SET NULL`). Retirar un proyecto elimina su historial, no sus archivos.

La creación comprueba que la ruta del plan coincide con la del proyecto registrado. **Las exclusiones son de sesión**: antes de cada escritura se vacía `plan.exclusions` en una copia del trabajo, sin modificar el plan en ejecución. El historial muestra todos los trabajos activos y los últimos 50 finalizados por orden de creación.

La vista `active_audits` reúne los trabajos `queued`, `running` y `cancelling`; mientras haya alguno, no se permite editar ni eliminar su proyecto. Al iniciar el orquestador se marcan como `interrupted` sin descartar resultados guardados ni reanudar la ejecución. El cierre de cada trabajo guarda en una transacción su estado, JSON, fecha de fin y métricas por motor (`motor.elapsed_ms`, `motor.passed` y `motor.nombre`).

Desde la fase 07, el JSON de cada resultado admite `findings` opcional (vacío si falta). Incluye rutas relativas, líneas y metadatos de reglas, nunca el texto leído. La limpieza de caché descarta también los índices en memoria de inventario y calidad, no el historial ni sus copias. No cambia la versión del esquema.

## Preferencias

Ejemplo de intercambio en Configuración → Exportar JSON / Importar JSON (texto, máximo 4096 bytes al importar):

```json
{
  "version": 1,
  "theme": "system",
  "language": "es",
  "storage": "local",
  "cpuPercent": 50,
  "memoryMb": 2048,
  "autoBackup": true
}
```

`theme`: `system`, `light` o `dark`; `language`: `es` o `en`; `storage`: `local` o `documents`. CPU: 10–100 %, memoria: 256–65536 MiB, enteros. Son preferencias para uso futuro, no límites de procesos activos. Se rechazan versiones, claves y valores no admitidos antes de escribir. El JSON interno omite `version` e incluye `setupComplete`, inicialmente falso. Solo al finalizar se guarda la configuración inicial. Importar y restaurar predeterminados conservan ese indicador y los proyectos.

No se solicitan ni almacenan claves, tokens ni contraseñas. La exportación no incluye nombres ni rutas. **SQLite y las copias no están cifrados**: no introducir secretos en nombres o rutas. Proteger el perfil y las copias con los permisos y el cifrado del sistema. En Unix los directorios privados se restringen a `0700`.

## Copias y recuperación

Crear copia desde Configuración o activar la copia automática en el cierre normal tras completar el asistente. La API de backup de SQLite genera una instantánea en un temporal del directorio de destino. Se valida y sincroniza antes de sustituir atómicamente `aegislab.backup.sqlite3`. Se conserva una generación por destino. La copia local va primero; los dos destinos no forman una transacción conjunta. Un fallo automático deja el indicador `backup.failed` si es posible, para avisar al iniciar. No hay garantía de copia tras un cierre forzado.

Ante corrupción reconocida, truncado o preferencias dañadas se valida una copia local antes de reemplazar la base. Se conserva el original en `aegislab.corrupt-*.sqlite3` y se avisa de la posible pérdida de cambios recientes. Un bloqueo o una versión futura no justifican restaurar. No se sustituye una base con diarios auxiliares pendientes.

Si no se puede restaurar, cerrar todas las instancias y **preservar el directorio completo**, incluidos los ficheros `-journal`, `-wal` y `-shm` si los hay. Trabajar sobre duplicados. Si existe una instantánea independiente conocida y válida en Documentos, con la aplicación cerrada apartar la base y sus auxiliares como conjunto y colocar una copia de esa instantánea como `aegislab.sqlite3`. Reabrir y comprobar los datos antes de descartar nada. Sin una copia válida, conservar los originales para recuperación especializada.

## Mantenimiento

Limpiar caché requiere confirmación y solo vacía `aegislab-cache`, sin seguir enlaces ni tocar el registro, copias, logs o proyectos. Los temporales de sesión se eliminan al salir normalmente; un fallo abrupto puede dejar restos. El log `aegislab.log` rota al iniciar una sesión con escritura o superar 1 MiB y conserva hasta tres archivos previos. Solo se registran eventos propios con mensajes fijos, sin contenido de proyectos ni valores de configuración.
