# Contrato de motores · Fase 07 parcial

El código fuente del contrato es `crates/core/src/audit/mod.rs`. El núcleo no depende de Tauri. Los motores son implementaciones Rust de `Scanner: Send + Sync`, registradas explícitamente en `Orchestrator::new`. No hay descubrimiento de ejecutables, carga de extensiones del proyecto ni comandos arbitrarios. Se distribuyen `inventory` y `quality`. `Probe` se compila exclusivamente con `cfg(test)`.

## Revisión de calidad

En «Código fuente → Nueva auditoría» elegir Completa, Profunda o Personalizada con `quality`, revisar exclusiones y aprobar el plan. Rápida solo incluye inventario. La revisión no acredita seguridad: `passed` siempre es cero.

En `crates/core/src/quality.rs`, `language` selecciona por extensión. Para ampliar el catálogo, definir una `Rule` con ID estable, tecnologías, gravedad, confianza, CWE opcional, descripción, evidencia fija, causa y recomendación. Conectar su reconocimiento en `analyze` y añadir controles positivo y negativo a `rule_pairs`. No guardar texto de entrada. Los siete identificadores actuales no tienen CWE asignada:

- `quality.todo`: confirma únicamente el texto TODO/FIXME tras un delimitador. No confirma que una tarea siga pendiente.
- `quality.rust.placeholder`, `quality.swift.discard`, `quality.python.except-pass`: implementación pendiente o tratamiento de errores por revisar.
- `quality.empty-catch`: Swift, PHP, JS y TS. `quality.debugger`: JS y TS. `quality.laravel.dd`: posible auxiliar de depuración en PHP, no demuestra instalación de Laravel.

Salvo el marcador, son heurísticas. No hay AST, resolución de símbolos, flujo de datos ni análisis entre archivos. Literales complejos, comentarios anidados, plantillas, macros, formatos multilínea y código generado pueden causar falsos positivos o negativos. Los pares de prueba no estiman precisión en proyectos reales.

Se reaplican `.gitignore` y exclusiones en cada recorrido; no se lee `.env*`. La reutilización depende de identidad de raíz, ruta y sello de metadatos, no de un hash de contenido. Si los metadatos no distinguen un cambio, limpiar caché y repetir. `files` incluye `reused`. Por motor: 512 KiB por archivo, 32 MiB de lecturas; `quality` conserva hasta 100 observaciones en orden de recorrido y las ordena por archivo y línea para mostrarlas. Con truncamiento, texto ilegible o sin archivos compatibles el resultado es parcial.

## Declaración y selección

`descriptor(&self) -> Engine` debe ser determinista, rápido y sin E/S. Cada motor declara un `id` estable y único, `version`, tecnologías compatibles, capacidades, requisitos, riesgo, estimaciones de CPU (%) y memoria (MiB), `timeout_ms` positivo y nombres de parámetros. `skip` empieza vacío; lo decide el planificador. No usar parámetros para transportar secretos.

| Perfil IPC | Selección previa a validar requisitos |
| --- | --- |
| `quick` | Capacidad `inventory` o `quick` |
| `full` | Sin `deep` ni `performance` |
| `deep` | Todo salvo `performance` |
| `performance` | Solo `performance` |
| `custom` | Identificadores seleccionados en el catálogo |

`gitHistory`, `webLab` y `authLab` son excepciones: solo se incluyen por selección expresa en `custom`. `plan_audit` admite un quinto argumento `auth` obligatorio exclusivamente para `authLab`; la matriz de expectativas queda vinculada al plan aprobado. Las comprobaciones y decisiones sintéticas no incrementan `passed`.

Solo se admite `readOnly`, exactamente `["local"]` y compatibilidad universal (`*`). Al preparar se abre la raíz registrada para fijar su identidad; no se enumeran archivos antes de aprobar. Un motor queda fuera por `profile`, `risk`, `requirements`, `technology` o `resources`. Hoy rápida, completa y profunda incluyen el mismo inventario; rendimiento no tiene motor. Nunca se sustituye por una simulación.

## Plan y autorización

1. `plan_audit(projectId, profile, exclusions, engines)` consulta el registro y las preferencias, valida patrones y devuelve un `Plan` con UUID, raíz, exclusiones, perfil, catálogo con motivos de omisión y concurrencia. El inventario aplica los límites de fase 04: 32 niveles, 50 000 entradas, 5 000 carpetas, hasta 512 KiB por archivo de contenido y 32 MiB de lectura total. Respeta `.gitignore` y las exclusiones predeterminadas. No sigue enlaces. La disponibilidad de lectura se comprueba durante la ejecución.
2. Tras la confirmación explícita del usuario, `approve_audit(planId)` consume el plan guardado en memoria, no una copia enviada por la interfaz. Caduca en 10 minutos y se conservan como máximo 32 planes. Se recalcula la selección y se rechazan cambios del plan, repetición, ausencia de motores elegibles o un proyecto retirado. SQLite comprueba la ruta al crear el trabajo. La aprobación fija el alcance, no congela el contenido del disco.
3. El UUID del trabajo es distinto del plan. Se admiten hasta 32 trabajos activos, incluidos los que esperan turno. El semáforo FIFO de Tokio da hasta dos plazas; un plan limitado a una ocupa ambas. Las preferencias reducen la concurrencia según el coste estimado por motor. No son cuotas del sistema operativo. Los motores de cada plan se procesan en orden.

## Ejecución cooperativa

`run(&self, context: Context<'_>) -> Result<Report, &'static str>` se ejecuta con `spawn_blocking`. Usar el descriptor de `context.scope`, nunca reabrir archivos a partir del texto de `context.plan.path`. No escribir en proyectos, acceder a red, iniciar procesos ni interpretar instrucciones de archivos. El contrato no es un sandbox. Aplican los [límites y la parada global](SECURITY_MODEL.md).

- Consultar `context.cancelled()` antes del trabajo y entre unidades acotadas. `context.progress(0..=99)` comunica trabajo medido, nunca un avance simulado con el reloj. El inventario tiene dos etapas: recorrido y resumen. El orquestador calcula el porcentaje global sobre motores incluidos; 100 % es procesamiento terminado, no éxito.
- `Report` devuelve `passed`, métricas numéricas por nombre y `partial`. El inventario devuelve `files`, `relevantFiles`, `bytes`, `languages`, `skipped`, `limited` y **cero** pruebas superadas. Las métricas no contienen contenido de archivos. No usar `passed` ni `elapsed_ms` como nombres de métricas adicionales.
- Para errores, devolver un código estático sin rutas, contenido ni secretos. Un fallo o un pánico recuperable del trabajador se registra por motor y no impide procesar los siguientes. Solo `completed` puede aportar pruebas superadas; `partial`, `failed`, `skipped`, `timedOut` y `cancelled` aportan cero.
- `cancel_audit(id)` solicita cancelación. El supervisor comprueba señales y plazos en intervalos de hasta 50 ms, descarta resultados tardíos y mantiene reservada la plaza hasta que el hilo sale. Tokio no puede interrumpir por fuerza una llamada bloqueante ya iniciada. Ningún motor debe depender de una espera ilimitada.

## Seguimiento y recuperación

`queued → running → completed | partial | failed | timedOut`. Una cancelación puede finalizar directamente desde la cola o pasar por `cancelling` hasta `cancelled`. `partial` conserva los resultados útiles de una ejecución incompleta. `skipped` es un resultado de motor, no una prueba ejecutada.

Tauri emite `audit-progress` con `{id, state, progress, engine, elapsedMs}`. `list_audits()` proporciona la instantánea persistida que consulta la interfaz, incluidas las últimas 50 ejecuciones terminadas. Los tiempos transcurridos usan reloj monotónico desde el inicio de ejecución; las fechas SQLite incluyen el encolado y el cierre. Se guarda cada resultado antes de continuar. Al reiniciar, los trabajos abiertos pasan a `interrupted` sin reejecutarse. Las exclusiones no se conservan. Véase [DATABASE.md](DATABASE.md).

Antes de registrar un motor, probarlo con fixtures temporales, incluyendo cancelación, tiempo agotado, errores y resultados incompletos. Pruebas del contrato: `cargo test --locked -p aegis-core audit::`.
