# Arquitectura
`src/` contiene presentación React, estilos y contrato IPC. `src-tauri/` compone la aplicación, resuelve rutas del sistema, gestiona archivos y expone comandos específicos. `crates/core/` contiene modelos, errores y almacenamiento sin dependencia de Tauri.

Flujo: React → invoke tipado → comandos Rust → Store → SQLite. El Store serializa acceso mediante Mutex; la configuración utiliza un único registro y migraciones transaccionales. La base se crea en el directorio de datos de la aplicación. El núcleo solo lee proyectos locales autorizados. La red es opcional y está limitada a consultas públicas de SCA.

## Escritorio · Fase 16 parcial

El motor optativo `desktop` es un `Scanner` del orquestador. Reutiliza `detection/walk.rs` para leer candidatos UTF-8 dentro de la raíz local revalidada, con los mismos límites, exclusiones, cancelación y apertura sin seguimiento de enlaces. Solo produce hallazgos léxicos de baja confianza; no conserva fragmentos fuente, procesa binarios/paquetes ni lanza aplicaciones o herramientas del sistema. La interfaz no recibe rutas adicionales ni incorpora un selector de archivos.

## Auditoría de bases de datos · Fase 13

`DatabaseLab.tsx` prepara mediante `plan_database` un plan exclusivo de `database`. El orquestador rechaza su selección genérica. `audit/database.rs` valida el formato cerrado antes de encolar y conserva el esquema inmutable en memoria, excluido de la serialización. Los adaptadores `Sqlite`, `Postgres` y `Mysql` aplican reglas específicas sobre metadatos. Solo el modo explícito sin JSON accede a `audit/database/sqlite.rs`, que genera su propia base de prueba. `Outcome.databaseChecks` alimenta el historial y la exportación de Informes sin migrar auditorías anteriores.

## Contratos de API · Fase 12

`ApiLab.tsx` envía el JSON seleccionado a `import_api_contract`. `audit/api/import.rs` lo reduce a rutas, métodos y esquemas de respuesta. El orquestador valida `Plan.api` también para entradas manuales y regresiones reimportadas. `apiLab` solo se admite en un plan personalizado exclusivo. `audit/api.rs` selecciona los casos por índice de ruta y clave de control antes de ejecutarlos. `api/server.rs` mantiene el estado solo durante un caso. `Outcome.cases` conserva esperado, observado y estado. Los campos nuevos son opcionales en el historial previo.

## Autenticación y autorización · Fase 11

`plan_audit` recibe `auth` solo para `authLab` en Personalizada. `AuthConfig` usa arreglos de tamaño fijo y categorías cerradas. El orquestador conserva la configuración en el plan de un solo uso, la compara al aprobar y reserva las dos plazas. `audit/auth/session.rs` proporciona el principal autenticado; `audit/auth.rs` contrasta la política esperada con la aplicación sintética, que solo recibe las cuentas y la variante. Los registros se reinician antes de cada operación.

`Outcome.matrix` contiene cuenta, rol, destino, acción, decisión esperada y observada. `checks` contiene las comprobaciones de sesión y middleware. Los campos nuevos de `job_json` son opcionales para leer historiales anteriores. Las métricas `matched` y `failed` suman ambos grupos, sin acreditar pruebas superadas del proyecto.

## Laboratorio web · Fase 10 parcial

`audit/web.rs` implementa `Scanner` con contratos cerrados y compara las respuestas del servidor en memoria `audit/web/server.rs`. No existe adaptador de red. El plan reserva las dos plazas para una sola ejecución. `Outcome.checks` viaja por el IPC existente y se guarda en `job_json`; su ausencia en historiales anteriores equivale a una lista vacía. `matched` distingue los casos sintéticos de `passed`. TLS sin evaluar implica `partial`.

## Dependencias · Fase 09

`src/Dependencies.tsx` → `scan_dependencies` → `ManualRead::dependencies`. Se comparten la barrera de parada, plazas, presupuesto, raíz por descriptor, `.gitignore` y exclusiones del proyecto. `sca/inventory.rs` agrupa por directorio, ecosistema y paquete. Límites: 4 MiB por archivo, 32 MiB por recorrido, 2048 archivos de dependencias y 20 000 entradas. `dependency_sbom` devuelve el último CycloneDX en memoria solo para su proyecto, sin releerlo.

`sca/feed.rs` consulta OSV por paquete (incluido RustSec mediante OSV) y `advisory.rs` contrasta las versiones localmente. GitHub Advisory Database y NVD complementan gravedad por identificador, no por similitud de nombres. `transport.rs` solo usa HTTPS a destinos fijos, sin redirecciones ni proxy del entorno. Hasta 120 solicitudes por actualización, ventana de 65 s, 5 s por intento, tres intentos como máximo, pausas por fuente, 429/Retry-After, cuatro páginas OSV y 4 MiB por respuesta.

`sca-v1.sqlite3`, en la caché privada de la aplicación, conserva metadatos por SHA-256 de ecosistema, nombre y versión. Se lee sin escritura en modo local. Una respuesta incompleta puede añadir coincidencias verificadas, pero no borrar avisos anteriores. Sin datos se informa cobertura parcial. No cambia el esquema de la base principal.

## Secretos y configuración · Fase 08

`secrets.rs` evalúa texto y metadatos sin E/S. `detection/walk/exposure.rs` recibe los candidatos prestados y calcula HMAC-SHA-256 truncado a 128 bits con clave aleatoria efímera por motor. Para reglas sin valor usa ruta y línea. Conserva una ubicación por coincidencia, priorizando mayor confianza. No hay caché de contenido ni campos de muestra en `Finding`. `review_finding` solo modifica la clasificación enumerada de un hallazgo de secretos en una auditoría finalizada, en transacción SQLite.

`detection/walk/git.rs` abre el índice y, solo con `gitHistory`, objetos locales por descriptor. Recorre árboles de commits sueltos, incluidos los no alcanzables desde ramas actuales. No interpreta hooks, remotos, alternates ni comandos. Los blobs se descomprimen en memoria bajo presupuesto; se filtran las rutas antes de aplicar reglas. No se verifica la integridad criptográfica del repositorio.

## Código fuente · Fase 07 parcial

`quality.rs` reconoce lenguajes y evalúa texto sin acceso al sistema de archivos. `SourceCache` implementa `Scanner` con id `quality`. Reutiliza `detection/walk.rs`: aplica filtros antes de consultar la caché y analiza un archivo a la vez. Solo conserva metadatos y observaciones de la última raíz en memoria. La caché se sustituye al terminar si no hubo limpieza ni otra publicación concurrente. Una cancelación durante el recorrido descarta el lote.

`Report.findings` pasa a `Outcome` y al historial local. «Código fuente» consume `list_audits` sin nuevo permiso de lectura; muestra trabajos activos y revisiones entre los últimos 50 trabajos terminados. Los archivos no se vuelven a abrir al consultar resultados históricos.

## Seguridad · Fase 06

`detection/walk/scope.rs` concentra la apertura por descriptor y las copias internas. El orquestador mantiene la capacidad de lectura fuera del JSON del plan. Comparte entre auditorías y detección manual una barrera de parada y un semáforo. `budget.rs` aplica controles cooperativos en los hilos de inventario. `security.rs` separa política de destinos y supervisión de procesos de cualquier transporte o lanzador; no existe backend de ejecución habilitado. `src/App.tsx` consulta y controla la parada por IPC. [Modelo de seguridad](SECURITY_MODEL.md).

## Orquestación · Fase 05

`audit/mod.rs` define `Scanner` y el motor de inventario. `audit/scheduler.rs` prepara planes de un solo uso, limita la cola y el paralelismo con Tokio y aísla los errores por motor. `audit_store.rs` persiste estados y resultados por etapas en SQLite. El adaptador Tauri comparte el `Store` mediante `Arc`, emite eventos y expone planificación, aprobación, seguimiento y cancelación a `src/Audits.tsx`. [Contrato y límites](SCANNER_DEVELOPMENT.md).

## Interfaz y almacenamiento · Fase 03

El escritorio carga estado, preferencias, proyectos y rutas gestionadas antes de mostrar el asistente o Inicio. Un fallo no equivale a una instalación nueva. El asistente mantiene un borrador hasta finalizar. En navegador solo se conservan datos durante la sesión; no se emula el núcleo.

`database.rs` coordina las transacciones y los repositorios `projects.rs` y `settings.rs`; `snapshots.rs` valida, publica y recupera copias. El registro guarda nombre y ruta sin inspeccionar el proyecto ni conceder acceso a su contenido. Las auditorías siguen vacías. El IPC de mantenimiento no admite destinos arbitrarios. [Esquema y ciclo de vida](DATABASE.md).

## Detección de proyectos · Fase 04

`crates/core/src/detection/` separa `walk.rs` (recorrido seguro y caché), `rules.rs` (clasificación por nombre y manifiesto) y `mod.rs` (`Detector`, resumen y contrato serializable). El `Detector` valida la raíz registrada y las exclusiones, recorre con `cap-std`/`cap-fs-ext` sin seguir enlaces ni salir del árbol, respeta `.gitignore` con `ignore`, aplica límites y solo conserva la caché si el resumen termina. Las tecnologías se derivan de evidencia real: confirmadas cuando el manifiesto o la configuración lo demuestran, probables cuando la evidencia es débil. `src-tauri` serializa las detecciones con un mutex asíncrono y una bandera de cancelación; la interfaz muestra alcance, tecnologías, inventario y repositorio. No se ejecuta código del proyecto.

### Decisiones visuales

- Tipografía del sistema y superficies neutras. El azul identifica selección y acciones principales, el verde indica disponibilidad comprobada y el rojo señala errores o acciones destructivas. Los estados incluyen texto.
- Barra lateral agrupada por tarea y plegada inicialmente por debajo de 900 px. La barra superior mantiene el contexto, el tema y las notificaciones a la vista. El contenido y la navegación se desplazan de forma independiente.
- Tailwind para composición, variables CSS para color y SVG para el escudo y los iconos Lucide. Se evita fijar la escala de píxeles del dispositivo. El modo automático escucha cambios del sistema y `prefers-reduced-motion` elimina las transiciones.
- Diálogos con foco contenido, cierre por Escape y retorno al control de origen o al contenido. Los avisos se anuncian y quedan disponibles en la sesión (últimos 20).
