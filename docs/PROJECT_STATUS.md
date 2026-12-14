# Estado — Fase 22 · Empaquetado de candidata (parcial)

## Fase 22 · Empaquetado de candidata (parcial)

La versión permanece en `1.0.0-rc.1`, candidata no estable. En Monterey 12.7.6 Intel se generaron y verificaron `.app`, `.zip` y `.dmg` para x86_64, y se compiló el objetivo arm64 desde Intel para producir los mismos formatos. El empaquetado ARM cruzado es evidencia de compilación, no prueba de ejecución en Apple Silicon. Los artefactos locales están en `release/macos/{intel,arm64}/` con sumas verificadas en `release/checksums/`; no se incluyen en Git ni se publicaron. La app está sin firma; no hay notarización. `release/licenses/` contiene inventario de metadatos de licencias, no un análisis legal completo.

`./build.sh [intel|arm64|all]` compila y empaqueta para macOS; `build-dmg.sh` crea un DMG desde una `.app` existente; `build-windows.sh` rechaza explícitamente el cruce Windows desde macOS; `build.ps1` describe la ruta nativa Windows NSIS/MSI/ZIP, no probada aquí. Se intentó `npm run tauri -- build --target x86_64-pc-windows-msvc --runner cargo-xwin --bundles nsis`; Tauri rechazó `nsis` como formato de bundle en este host antes de compilar, por lo que el cruce Windows no está verificado. El MSI requiere build Windows nativo.

No se ejecutaron las aplicaciones ni se probaron primera ejecución, cierre/reapertura, persistencia, instalación, actualización o desinstalación. No hay prueba nativa en Apple Silicon ni Windows x64/ARM64; tampoco firma, notarización ni publicación. Mantener RC y no declarar distribución lista.

**Verificación de Fase 22:** `./build.sh intel` y `./build.sh arm64` terminaron con estado 0; cada ejecución pasó `npm run typecheck`, 126 pruebas `aegis-core`, build optimizado y verificación SHA-256 de seis archivos regulares. `node scripts/verify-artifacts.mjs --verify release/macos/intel` y el equivalente `arm64` pasaron. `file` confirma Mach-O x86_64 y arm64; `vtool -show-build` reporta `minos 12.0`, SDK 13.1. ZIP contiene la app y avisos de licencias. No se ha probado apertura ni instalación de estos artefactos.

---

## Fase 21 · Autoauditoría y riesgos de distribución

Se creó [SELF_AUDIT.md](SELF_AUDIT.md) con hallazgos, alcance revisado, pruebas y limitaciones. La revisión detectó y corrigió una fuga alta de privacidad: con anonimización activada, el JSON de informes podía conservar rutas en exclusiones y errores dentro de metadatos. La exportación anonimizada ahora usa una lista explícita de campos permitidos, elimina esos datos y anonimiza rutas reconocibles en texto. `npm run test:reports` incluye pruebas de regresión para esta protección y para el modo no anonimizado explícito.

No se encontró una vulnerabilidad crítica demostrable en las áreas revisadas, pero esto no acredita seguridad total ni preparación para distribuir. No se ejecutaron autoauditorías sobre el proyecto: Fase 06 mantiene bloqueados análisis dinámicos/ejecución de targets hasta verificar aislamiento nativo. Tampoco se lanzaron procesos para medir tiempo real de inicio, RAM, CPU o I/O. La compilación web mide un bundle JS minificado de 747.85 kB (223.67 kB gzip), sobre el aviso de 500 kB.

Pendientes de distribución: validar de forma nativa macOS Monterey y Windows objetivo; firmar/notarizar y probar instaladores, actualización y recuperación; revisar avisos actuales de dependencias con fuentes aprobadas; decidir cifrado/controles para datos locales; probar rendimiento con protocolo seguro; limitar/paginar informes grandes; y verificar garantías de ruta/cancelación en plataformas objetivo. CI compila macOS 13/Windows, no equivale a esos ensayos ni genera instaladores. No declarar el producto invulnerable o aprobado para distribución.

**Verificación ejecutada:** `npm run test:reports` (2 pruebas), `npm run lint`, `npm run typecheck`, `npm run build`; `cargo fmt --all -- --check`, `cargo test --workspace --offline --locked` (131 pruebas), `cargo clippy --workspace --all-targets --offline --locked`, `cargo check --workspace --offline --locked` y `git diff --check` completados. Clippy/check conservan el aviso existente de `workspace.package.authors`; Vite advierte chunk >500 kB. Sin pruebas gráficas, Monterey, Windows local, escaneo dinámico, red, firma o medición de recursos en ejecución.

---

# Histórico — Fase 20 · Regresiones y CI/CD (parcial)

## Fase 20 · Comparación de auditorías y CI (parcial)

La comparación pairwise disponible desde Informes exige dos auditorías del mismo proyecto. El núcleo compara hallazgos por motor, ID de regla, ruta normalizada (sin línea) y CWE o descripción normalizada; informa hallazgos nuevos/resueltos y cambios de severidad/confianza, además de cobertura de motores. Una ausencia solo se declara resuelta si el motor estaba planificado y terminó sin error en la auditoría posterior. Una comparación de dos ejecuciones no afirma reaparición; rule/path shifts pueden alterar identidad. No se registran todavía versiones de reglas/configuración/bases ni se comparan rendimiento, estabilidad o inventarios de dependencias como series históricas.

GitHub Actions en macOS y Windows ejecuta formato, Clippy, pruebas, comprobaciones Rust, lint, TypeScript, build web y validación de dependencias. Solo publica como artefacto inspeccionable el frontend estático `dist/`; no crea paquetes nativos, versiones ni releases. No ejecuta auditorías dinámicas contra proyectos ni publica datos privados. CLI, integración Git local visible/diffs, auditorías incrementales, políticas de release/gates configurables, métricas/gráficas históricas y reaparición de tres o más ejecuciones siguen pendientes. La persistencia actual conserva un historial acotado.

**Verificación local:** suite workspace antes del caso adicional: `cargo test --workspace --locked --offline` (130 aprobadas); `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --locked --offline` (sin errores; aviso previo `workspace.package.authors`); `cargo check --workspace --locked --offline` (sin errores); `npm run lint`, `npm run typecheck`, `npm run build` y `git diff --check` correctos. Tras añadir cobertura del motor ausente: `cargo test -p aegis-core regression --locked --offline` (8 aprobadas, 118 filtradas) y `git diff --check` correctos. Vite advierte chunk minificado >500 kB (747.53 kB). Las pruebas Windows solo se ejecutan en Actions, no localmente; no se probó en Monterey.

---

# Histórico — Fase 19 · Informes (parcial)

## Fase 19 · Informes (parcial)

La pantalla Informes consume trabajos guardados y permite seleccionar un trabajo o todos, filtrar/buscar hallazgos y exportar JSON, Markdown, HTML, XML, CSV y SARIF; también dispone de exportación JSON por categoría. Deduplica dentro de cada trabajo usando severidad, ubicación, descripción, tecnología y CWE normalizados, conservando motores e IDs contribuyentes. La anonimización/redacción es predeterminada y configurable. HTML ofrece impresión local del navegador como PDF.

Estados no completados y errores explícitos se marcan para revisión; también se marca incompleto cualquier motor planificado sin resultado completado. Métricas positivas ni campos `findings` opcionales omitidos se interpretan por sí solos como fallo. La deduplicación solo ocurre dentro del mismo trabajo y conserva separados los hallazgos con diferencias en revisión, evidencia, causa o recomendación. Los exports declaran metodología y limitaciones y no inventan CVE, CVSS, fechas ni scores. Pendientes: historial de estados, indicadores y puntuaciones, gráficas, timestamps/versionado de esquema, formato PDF directo, pruebas frontend específicas y exportación por categoría en formatos distintos de JSON. La búsqueda de texto afecta vista y export; no hay suites automáticas para esta característica.

**Verificación · macOS actual:** `npm run lint` (ESLint sin errores), `npm run typecheck`, `npm run build` y `git diff --check` completados. Vite advierte que el bundle minificado supera 500 kB (745.04 kB). Sin pruebas frontend automatizadas, exportaciones interactivas, validación gráfica ni pruebas en Monterey/Windows.

## Fase 18 · Asistente IA local (plantillas únicamente)

La pantalla Asistente IA usa exclusivamente hallazgos activos de auditorías guardadas. Permite seleccionar hallazgos, anonimizar rutas a nombre base, previsualizar y generar plantilla Claude Code/Codex tras consentimiento explícito de copia. La salida se sanitiza de correos y patrones comunes de credenciales; conserva solo descripción, severidad, recomendación y ubicación mínima. La plantilla pide contexto/problema, evidencia y archivos disponibles, propuesta defensiva mínima, pruebas y aceptación; indica que texto de hallazgo es dato no confiable. No ejecuta comandos, ataques ni cambios, y no amplía el alcance del proyecto.

La vista previa y el portapapeles contienen únicamente el texto seleccionado y sanitizado; revisar igualmente antes de compartir, ya que la sanitización no garantiza retirar todos los datos sensibles. No hay llamadas de red, adaptadores de proveedor ni almacenamiento de claves. Requisitos de seguridad y matriz de contratos evaluados: [IA opcional](AI_INTEGRATIONS.md). Se mantienen pendientes los adaptadores DeepSeek, Qwen, NVIDIA NIM, OpenRouter, Gemini, Ollama Cloud y OpenAI-compatible/custom, keychain nativo, streaming, límites/cancelación, cuotas/reintentos y costo verificable. No se comparan tokens sin tokenizer exacto; no se prueban conexiones reales.

**Verificación:** `npm run typecheck` y `npx eslint src/Assistant.tsx src/App.tsx --max-warnings 0` completados; no hubo conexiones de red. No se añadieron pruebas automatizadas para sanitización/plantillas.

## Fase 17 · Catálogo, todavía sin ejecución

La Fase 17 no instala, descarga ni ejecuta herramientas externas. `docs/SECURITY_MODEL.md` mantiene bloqueado el lanzamiento de procesos hasta verificar aislamiento nativo, límites efectivos, red/archivos/credenciales y cierre de descendientes en macOS y Windows. No se añade un ejecutor ni se eleva esta barrera. El núcleo sigue funcionando sin integraciones.

Evaluación y estado: Gitleaks, OSV-Scanner y cargo-audit son candidatos prioritarios; las otras herramientas examinadas son Semgrep, OWASP ZAP, cargo-deny, Trivy, k6, cargo-fuzz y Playwright. El panel de componentes comprueba existencia solo en rutas fijas conocidas de Unix, sin recorrer PATH ni ejecutar `--version`; macOS/Windows no tienen paridad de detección y no se obtiene versión. No hay adaptadores funcionales; gestor de instalación, descarga autorizada, verificación de integridad, actualización, cancelación y desinstalación quedan pendientes de evidencia de aislamiento. No se redistribuye ningún binario.

ZAP, k6 y Playwright implican pruebas dinámicas/servicios; cargo-fuzz compila y ejecuta código objetivo. No pueden limitarse aún con garantías suficientes y permanecen bloqueados. Las opciones estáticas restantes siguen pendientes de parser de salida y normalización/deduplicación. Licencias, plataformas, arquitecturas, dependencias, consumo, formatos y condiciones de redistribución por herramienta se documentan en [evaluación de integraciones](INTEGRATIONS.md); compatibilidad de las distribuciones en Monterey y Windows no validada.

**Verificación:** documentación/catálogo únicamente; no se descargaron ni lanzaron herramientas o proyectos. Fase 06 sin cambios.

---

# Histórico — Fase 16 · Aplicaciones de escritorio

## Fase 16 · Inspección estática parcial

En **Nueva auditoría → Personalizada**, selecciona `Seguridad de aplicaciones de escritorio`, prepara el plan y autoriza la lectura del proyecto local registrado. El escáner reutiliza el recorrido acotado y sin seguimiento de enlaces. Si el proyecto autorizado es un directorio `.app`, inspecciona únicamente los archivos de texto UTF-8 admitidos; no abre ni ejecuta binarios. No admite rutas arbitrarias, archivos `.exe`/`.msi`, extracción de paquetes ni tráfico de red.

La primera versión busca marcadores léxicos de creación de procesos, permisos WebView/CSP amplios, límites IPC de Tauri y entitlement de sandbox desactivado. Son heurísticas de baja confianza, no confirman vulnerabilidades ni demuestran el comportamiento efectivo. Las observaciones no incluyen fragmentos fuente y se integran con los hallazgos normales del orquestador. El informe indica archivos candidatos revisados y queda parcial si se alcanza un límite o se omiten entradas; cero archivos compatibles no equivale a una revisión limpia.

**Límites:** no hay parser de paquetes, plist binario, entitlements semánticos, firma/integridad, adaptadores nativos macOS/Windows, evaluación de compatibilidad/distribución, permisos efectivos, almacenamiento/credenciales, dependencias dinámicas, recuperación, excepciones ni consumo de recursos. `.exe` y `.msi` no se analizan. Firma no verificada no significa archivo malicioso. Fase 06 mantiene bloqueada toda ejecución dinámica; tampoco se lanzan herramientas del sistema desde el motor.

**Verificación · macOS actual:** `cargo fmt --all -- --check`, `cargo test --workspace --offline --locked` (126 pruebas en 3 suites), `cargo clippy --workspace --all-targets --offline --locked`, `cargo check -p aegislab --offline --locked --target x86_64-apple-darwin`, `npm run lint`, `npm run typecheck` y `npm run build` completados. Clippy solo mantiene el aviso previo de `workspace.package.authors`; Vite advierte que el bundle minificado supera 500 kB (727.63 kB). Los tests de escritorio usan fixtures sintéticos; no se ejecutaron binarios ni proyectos objetivo. Sin prueba gráfica, Windows, verificación nativa de firma ni validación en Monterey.

---

# Histórico — Fase 13 · Bases de datos

## Fase 15 · Rendimiento controlado (parcial)

Motor sintético exclusivamente en memoria, sin URL, ruta, procesos ajenos ni red; cada tarea hace un cálculo fijo pequeño, no ejecuta código del usuario ni representa una carga de aplicación real. `basic`, `concurrency`, `stability` y `custom`; progresivo (`ramp`) y recuperación (`recovery`) rechazan start como no soportados. Máximo 30 s por perfil disponible, 2 tareas, 10 operaciones sintéticas/s y 300 operaciones. Latencias de tareas completadas, retenidas hasta 300 observaciones; percentiles calculados de esas tareas. Refresh de sysinfo cada 200 ms o más, independiente del planificador. Serie (120) e historial de sesión (20) acotados; stop guarda resultado parcial. CPU/memoria del proceso actual vía sysinfo; hilos, disco y memoria total no medidos. Arranque, recuperación y tendencia de fuga sin medición. El pico es la muestra de mayor memoria; la tasa de error se presenta como porcentaje. No hay comparación analítica de versiones, cuota dura de memoria ni auto-stop por presión del host; no se ejecuta en proceso aislado. Los topes de duración y operaciones limitan la carga sintética. Fase 06 sigue bloqueando ejecución dinámica de targets.

**Validación · macOS actual:** `cargo fmt --all -- --check`, `cargo test --workspace --offline --locked` (121 pruebas), `cargo check -p aegislab --offline --locked --target x86_64-apple-darwin`, `cargo clippy --workspace --all-targets --offline --locked`, `npm run lint`, `npm run typecheck` y `npm run build` completados. Clippy no detecta problemas; persiste aviso de `workspace.package.authors`. Build web advierte chunk minificado >500 kB. Sin ejecutar el workload, medir equipo ni probar gráficamente; Monterey/Windows no validados en esta fase. sysinfo 0.40.5 declara MSRV 1.95.

## Fase 14 · Fuzzing controlado (harness de pruebas)

Banco Rust de pruebas reproducibles con semilla fija, generador acotado (512 casos, 256 KiB por entrada y plazo de 2 s), deduplicación/minimización de fallos y captura de panics. El corpus incorpora entrada vacía, Unicode, nulo, booleanos/tipos, extremos numéricos, JSON/XML/CSV inválidos y bytes sintéticos dañados. El único target seleccionado es el importador de contratos API en memoria, invocado desde tests; no existe selección de targets de usuario, ejecución externa, cobertura ni prueba dinámica de proyectos. La repetición se obtiene ejecutando el test con la misma semilla incorporada.

**Límites explícitos:** el plazo es cooperativo entre casos (no interrumpe un parser colgado), no hay límite duro de memoria, cancelación externa, persistencia/exportación de regresiones ni medición de cobertura. Por ello este harness no satisface esos controles para ejecuciones de componentes potencialmente bloqueantes; la Fase 06 sigue bloqueando ejecución dinámica y procesos externos. No mide XML/CSV de parsers (solo son entradas malformadas del corpus).

**Verificación · macOS actual:** `cargo fmt --all -- --check`, `cargo test --workspace --offline --locked` (117 pruebas), `cargo clippy --workspace --all-targets --offline --locked`, `cargo build --workspace --offline --locked`, `npm run lint`, `npm run typecheck` y `npm run build` completados. Clippy no informa problemas nuevos; se conserva el aviso previo de `workspace.package.authors`. Sin cobertura medida, Windows, pruebas gráficas ni targets externos.

En **Bases de datos**, elegir un proyecto autorizado. El modo predeterminado es **Análisis estático de solo lectura**. Descargar la plantilla del motor, sustituir los ejemplos por metadatos verificados, omitir los datos opcionales desconocidos y seleccionar el JSON local. Preparar y aprobar el plan. **Informes** muestra las revisiones de bases de datos y permite descargar sus resultados en JSON por categoría: integridad, rendimiento, seguridad y recuperación.

- El analizador contrasta PK, UNIQUE, nulabilidad, tipos y destinos de FK, índices duplicados y cobertura de sus prefijos. Compara versiones declaradas de esquema y migración. La clasificación de columnas y los permisos declarados permiten señalar posibles lecturas públicas de datos sensibles.
- SQLite, PostgreSQL y MySQL tienen adaptadores de metadatos, no conexiones a servidores. Los indicadores de transacciones, durabilidad, controles de integridad, privilegios, cifrado, recorridos completos, esperas, copias y restauraciones son **declaraciones del JSON**. No demuestran el estado de un sistema real. La ausencia de evidencia bloquea el control correspondiente. Una señal de rendimiento no se clasifica como vulnerabilidad.
- **Laboratorio SQLite**, opcional y con aprobación independiente: seis comprobaciones en copias sintéticas desechables. Verifica respaldo y restauración con páginas pendientes en WAL, reversión de transacción, contención, detección de cabecera dañada, rechazo de una FK inválida y uso del índice en el plan de consulta.

Límites: JSON de 128 KiB, 32 tablas y hasta 32 elementos por lista, 3 s por motor, ejecución en serie y parada global. No se abre la base del proyecto, no se importan sentencias ni se corrigen datos originales. Sin verificación del temporal privado se bloquea el laboratorio, incluido Windows. [Formato y límites de la evidencia](DATABASE.md#metadatos-de-auditoría--fase-13).

**Verificación · macOS 12.7.6 Intel:** 115 pruebas de Rust aprobadas, incluidas las seis comprobaciones del laboratorio SQLite, el bloqueo de temporales dentro del proyecto, el rechazo de entradas no válidas y el flujo de aprobación, análisis y persistencia para los tres motores. Formato, Clippy, compilación Rust, ESLint, TypeScript y Vite correctos salvo el aviso previo de `authors`. Sin pruebas nativas en Windows, descarga interactiva del informe ni conexión a bases reales.

## Fase 12 · Contratos y regresiones de API en memoria

En **API y comunicaciones**, elige un proyecto autorizado, importa un JSON o define rutas manuales. Selecciona el servidor sintético correcto o incorrecto, prepara el plan y aprueba la simulación. El historial agrupa casos por ruta, método y categoría. **Preparar repetición** crea un nuevo plan de un solo caso. **Exportar casos JSON** guarda la configuración para volver a importarla, no las respuestas ni el documento original.

- REST: GET, HEAD, OPTIONS, POST, PUT, PATCH y DELETE. OpenAPI 3 y Swagger 2 en JSON: primera respuesta 2xx, objetos o listas de objetos, referencias locales limitadas y seguridad declarada. Postman 2.0/2.1: rutas y tipos inferidos de ejemplos. Sin 2xx se propone 200 como ejemplo, no como evidencia. Máximo 256 KiB, 16 rutas/métodos y 16 campos por respuesta.
- Se comprueban forma, tipos, obligatoriedad, nulos, extremos enteros o de longitud, campos adicionales, método, estado, sesión y rol sintéticos, repetición, paginación, excepciones y cuota. Para comparar respuestas, incluye por ejemplo `/v1/items` y `/v2/items` con el mismo método. La compatibilidad considera estado, sesión, forma y garantías de los campos anteriores.
- GraphQL y WebSocket son modalidades manuales: se simulan límites de profundidad y coste (4 y 20), eco y cierre. No se interpretan consultas, SDL ni tramas reales. Sin YAML, validación completa de JSON Schema, esquemas de entrada ni validación recursiva de objetos anidados. La falta de evidencia se muestra como bloqueo y resultado parcial.

**Alcance:** cada caso usa un servidor de prueba Rust en memoria. No se abre ningún puerto ni se contacta al proyecto. Los fallos describen la simulación, no vulnerabilidades de una API real. Las pruebas de transporte siguen bloqueadas por la [Fase 06](SECURITY_MODEL.md).

**Verificación · macOS Monterey Intel:** 112 pruebas de Rust aprobadas, incluidas importación, descartes, límites, aprobación, servidores correcto e incorrecto y repetición individual. Formato, Clippy, compilación Rust, ESLint, TypeScript y Vite correctos; aviso previo de `authors`. Sin verificación interactiva de la descarga ni en Windows.

## Fase 11 · Autenticación y autorización en laboratorio

En **Nueva auditoría → Personalizada**, seleccionar `authLab`. Elegir la aplicación ficticia, asignar rol y organización a U1, U2 y U3, configurar permisos esperados y aprobar el plan. Deben estar representadas las dos organizaciones. No se solicitan credenciales. El laboratorio **no ejecuta ni certifica la aplicación registrada**: la [Fase 06](SECURITY_MODEL.md) mantiene bloqueados los servicios reales.

| Política de referencia | Registros propios | De otra cuenta de la misma organización | Administración |
| --- | --- | --- | --- |
| Lector | Leer | Ninguno | No |
| Editor | Crear, leer, modificar y eliminar | Ninguno | No |
| Administrador | Todas | Todas | Sí |

Los permisos editados cambian las expectativas, no la aplicación de prueba. El acceso entre organizaciones siempre debe denegarse. Cada ejecución compara 36 operaciones (tres cuentas × tres propietarios × cuatro acciones) y tres accesos administrativos. La aplicación incorrecta permite lecturas ajenas, acceso administrativo sin el rol y entrada anónima a administración. Con la configuración inicial genera nueve discrepancias, incluida la del middleware. «Completada» indica que se evaluaron los casos, no que todos coincidieron.

El informe añade 27 controles de inicio y cierre, expiración y revocación, JWT HS256, cookies, recuperación, MFA simulado, política de contraseñas, bloqueo tras tres fallos sintéticos y middleware. Son pruebas de componentes con reloj simulado, no flujos de navegador, correo ni proveedores externos. Se conservan las categorías del plan y los resultados, no los secretos de sesión. Para reproducir las pruebas: `cargo test -p aegis-core --offline --locked auth`.

## Fase 10 · Regresión web local (parcial)

En **Nueva auditoría → Personalizada → Regresión web sintética**, revisar el alcance y aprobar el plan. `webLab` evalúa exclusivamente un servidor de prueba en memoria. **No audita la aplicación registrada.** La [Fase 06](SECURITY_MODEL.md) no proporciona aislamiento verificado ni prueba de identidad de servidores. No se admiten destinos, sockets, proxies, procesos ni tráfico de red. TLS queda bloqueado y el informe es parcial.

Se contrastan 19 respuestas internas: encabezados, cookie, inicio/cierre y sesión posterior, CORS, métodos anunciados, depuración, error, redirección, formulario, tipo de archivo, consulta parametrizada SQLite en memoria, codificación HTML, token CSRF, catálogo de destinos, catálogo de archivos, acceso anónimo y tipo de entrada. Los controles de SQL, XSS y SSRF solo demuestran el comportamiento de esos ejemplos. No se cargan archivos ni se siguen enlaces. Profundidad 0, concurrencia 1, plazo de 2 s y parada cooperativa.

Cada caso conserva expectativa, observación, evidencia mínima, confianza y referencia (OWASP WSTG, ASVS 4.0.3, Top 10:2021 o CWE). Las coincidencias sintéticas no cuentan como pruebas superadas del proyecto. `cargo test -p aegis-core --locked --offline web`: seis pruebas aprobadas, incluidas respuestas alteradas, privacidad, selección explícita y persistencia. Pendientes: aislamiento nativo, transporte HTTP real y negociación TLS. Sin validación interactiva ni Windows.

## Fase 09 · Análisis de composición de software

**Dependencias** permite analizar un proyecto registrado, buscar paquetes y filtrar por ecosistema, relación, avisos o actualización disponible. El inventario se obtiene de archivos, no de los binarios instalados. Una versión bloqueada o fijada es evidencia de resolución, no prueba de instalación. El SBOM CycloneDX 1.5 JSON incluye todo el inventario del último análisis, sin aplicar los filtros de pantalla.

| Ecosistema | Manifiestos y bloqueos iniciales |
| --- | --- |
| crates.io | Cargo.toml y Cargo.lock |
| npm | package.json, package-lock.json / npm-shrinkwrap.json v1–3, pnpm-lock.yaml 5/6/9 y yarn.lock clásico o Berry |
| Packagist | composer.json y composer.lock |
| PyPI | requirements.txt y variantes dev/test, pyproject.toml, poetry.lock, uv.lock y Pipfile.lock |
| SwiftURL | Declaraciones literales HTTPS en Package.swift y pins con versión de Package.resolved |

Cada directorio se resuelve por separado. Se vinculan declaraciones directas con entradas compatibles del bloqueo; las restantes se clasifican como transitivas. Sin manifiesto, con varios candidatos, bloqueos obsoletos o workspaces con bloqueo compartido, esa relación puede ser incompleta. No se reconstruye el grafo de instalación ni se evalúan marcadores de plataforma, scripts, dependencias locales o ramas Git. Los rangos sin versión inequívoca no generan avisos.

**Sin datos de avisos** no equivale a **Sin coincidencias**. Una actualización disponible compara versiones del registro y no prueba vulnerabilidad ni corrección. Cada aviso indica el intervalo o versión coincidente y su referencia OSV. Solo se muestra corrección si existe un evento `fixed` aplicable. Para Python y Composer se comparan versiones numéricas; versiones explícitas de OSV también pueden coincidir literalmente. Las licencias se muestran cuando constan en el bloqueo o en metadatos de la versión. Swift no consulta un registro de versiones.

La fecha global es la consulta más reciente conservada; revisa también la fecha por paquete. **Parcial** indica límites, errores, versiones no resueltas o cobertura incompleta. Se puede volver a actualizar para priorizar paquetes sin datos o antiguos. La actualización no descarga una réplica íntegra de las bases. [Arquitectura y límites](ARCHITECTURE.md) · [Privacidad](../PRIVACY.md).

## Verificación de fase 09 · macOS 12.7.6 Intel

- `cargo test --workspace --offline --locked`: 97 pruebas aprobadas en tres suites. Fixtures de manifiestos, bloqueos, intervalos, registros, paginación, límites HTTP, caché, exclusiones y SBOM. La prueba con lodash distingue 4.17.20 de 4.17.21 para GHSA-35jh-r3h4-6jhm.
- `cargo fmt --all -- --check`, `cargo clippy --workspace --locked --offline --all-targets`, `cargo build --workspace --offline --locked`, `npm run lint` y `npm run build` completados. Cargo advierte que el campo `workspace.package.authors` no se utiliza.
- Sin consultas a servicios reales. No se verificaron la descarga interactiva desde el WebView ni Windows.

## Fase 08 · Secretos y configuración

En **Nueva auditoría**, Completa y Profunda incluyen `secrets`. Personalizada permite elegir por separado los archivos actuales y `gitHistory`. El primero revisa también nombres del índice Git local; el segundo examina versiones de archivos en commits locales, sin ejecutar Git, modificar el repositorio, consultar remotos ni probar credenciales.

Se detectan indicios de claves API, tokens, contraseñas, claves privadas, credenciales de bases de datos y nube, JWT, archivos `.env`, certificados, archivos sensibles versionados, permisos amplios, CORS abierto y configuraciones inseguras de producción o Tauri. Patrones, contexto y entropía distinguen ejemplos, candidatos probables y coincidencias de alta confianza. No prueban validez ni exposición pública.

**Auditorías** muestra la ubicación, evidencia sin valores y recomendaciones específicas. Permite excluir por falso positivo, dato sintético o riesgo aceptado y restaurar desde «Mostrar excluidos». Las decisiones se guardan por hallazgo y auditoría. El identificador HMAC deduplica por regla y candidato dentro de cada motor, sin conservar la clave ni el candidato.

Límites: texto UTF-8, hasta 512 KiB por archivo, 32 MiB por recorrido y 100 hallazgos por motor. El árbol respeta `.gitignore`; el índice y el historial aplican las exclusiones explícitas incluso cuando una ruta ya no existe. Índice SHA-1 v2/v3 y objetos sueltos; los paquetes o formatos no admitidos dejan la revisión parcial. No se inspeccionan ACL de Windows.

## Verificación de fase 08 · macOS 12.7.6 Intel

- `cargo test --workspace --offline --locked`: 72 pruebas aprobadas en tres suites. Las pruebas del motor usan datos sintéticos e incluyen exclusiones, restauración, deduplicación, ausencia de valores en resultados y SQLite, historial opcional y límites de Git.
- Correctos: `cargo fmt --all --check`, `cargo clippy --offline --workspace --all-targets --locked`, `npm run lint`, `npm run typecheck`, `npm run build`, `cargo build --offline --locked -p aegislab --features custom-protocol` y `git diff --check`. Persiste el aviso previo de `workspace.package.authors`.
- Sin ejecución gráfica nativa ni pruebas en Windows o Apple Silicon.

## Histórico · Fase 07 parcial

«Código fuente» muestra las observaciones de `quality`, motor Rust de lectura local para calidad y mantenimiento. Siete reglas léxicas con pares de prueba en Rust, Swift, PHP (incluido un indicio de Laravel), JavaScript, TypeScript y Python. Incluye exclusiones, caché incremental en memoria, cancelación cooperativa, historial y distinción entre marcador textual y heurísticas. [Uso y límites](SCANNER_DEVELOPMENT.md).

No es un SAST de seguridad completo. No implementa búsqueda de vulnerabilidades, análisis de memoria o concurrencia, seguimiento de recursos ni Tree-sitter. Las pruebas sintéticas no miden precisión en aplicaciones reales.

## Verificación de fase 07 · macOS Monterey Intel

- `cargo test --workspace --locked`: 62 pruebas aprobadas en tres suites. Incluyen reglas, persistencia sin extractos, perfiles, cambios de archivos, cancelación, exclusiones, limpieza y truncamiento.
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked`, `npm run lint`, `npm run typecheck`, `npm run build`, `cargo build --locked -p aegislab --features custom-protocol` y `git diff --check` correctos. Aviso previo por `workspace.package.authors`.
- Sin ejecución gráfica nativa, Windows ni Apple Silicon en esta fase. Sin nuevos paquetes ni cambios en los lockfiles.

## Histórico · Fase 06

Inventario estático de lectura con alcance por descriptor, identidad revalidada al aprobar y ejecutar, control cooperativo de CPU, memoria y duración y parada global persistente. Copias internas privadas y acotadas en macOS. Políticas de destinos, redirecciones, proxies y supervisión de hijos sin transporte ni lanzador. No se autorizan pruebas dinámicas, ofensivas ni procesos externos. [Seguridad](SECURITY_MODEL.md) · [Amenazas](THREAT_MODEL.md).

## Verificación de fase 06 · macOS Monterey Intel

- `cargo test --workspace --locked`: 57 pruebas aprobadas en tres suites. Incluyen sustitución de raíz, copias y errores de alcance, argumentos, parada y reinicio, presupuesto, destinos, redirecciones y cierre de árboles con dobles.
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked`, `cargo build --locked -p aegislab --features custom-protocol`, `npm run lint`, `npm run typecheck` y `npm run build` correctos. Aviso previo de Cargo sobre `workspace.package.authors`.
- Sin verificación gráfica nativa de esta fase, Windows ni Apple Silicon. En Windows las copias de prueba se deniegan. Las cuotas nativas, el aislamiento de procesos y la terminación de hijos reales no están acreditados: la ejecución sigue bloqueada.

## Histórico · Fase 05

Orquestador Tokio con contrato `Scanner` en Rust, cola acotada a 32 trabajos activos, hasta dos ejecuciones simultáneas según recursos, eventos estructurados, progreso por etapas, cancelación cooperativa, plazos y resultados independientes por motor. Los planes y los trabajos tienen UUID distintos. Solo se encola tras aprobar un plan vigente, de un solo uso, revalidado por el núcleo.

«Nueva auditoría» permite preparar perfiles rápida, completa, profunda, rendimiento y personalizada. El único motor disponible es `inventory`: reutiliza la detección local en modo de lectura, sin ejecutar código ni contabilizar el inventario como pruebas de seguridad. Los tres primeros perfiles coinciden por ahora; rendimiento queda sin motor y no se puede iniciar. Los motores de prueba solo existen en tests automatizados.

«Auditorías activas» muestra estados, progreso, tiempos, métricas y cancelación. SQLite v3 conserva resultados parciales y marca trabajos inconclusos como interrumpidos al reiniciar, sin reanudarlos. El registro bloquea cambios de proyecto durante la ejecución. [Contrato de motores](SCANNER_DEVELOPMENT.md) · [Almacenamiento](DATABASE.md).

## Verificación de fase 05 · macOS Monterey 12.7.6 Intel

- `cargo fmt --all --check`, `cargo test --workspace --locked` (43 pruebas aprobadas), `cargo clippy --workspace --all-targets --locked` y `cargo build --locked -p aegislab --features custom-protocol` correctos. Aviso previo: `workspace.package.authors` sin usar.
- `npm run lint`, `npm run typecheck`, `npm run build` y `git diff --check` correctos.
- Fixtures temporales: inventario real con exclusiones, aprobación obligatoria y de un solo uso, rechazo de planes obsoletos o vacíos, concurrencia, cancelación en cola y en ejecución, eventos, tiempo agotado, error y pánico aislados, omisiones, persistencia al reabrir, recuperación parcial, migración y reversión de esquema, restauración de copia v2 y bloqueo de cambios mientras hay trabajos activos.
- `cargo metadata --offline` para todas las plataformas no pudo descargar `atk` de Linux. No impidió las comprobaciones locales con lockfile. No se probó la nueva pantalla en una sesión gráfica nativa, Windows ni Apple Silicon. Las estimaciones no son cuotas del SO y no hay aislamiento de procesos ni pruebas dinámicas.

## Histórico · Fase 04

Detector universal de proyectos locales implementado en el núcleo Rust. Desde la interfaz se registran, editan, retiran y seleccionan proyectos; retirar uno del registro no borra sus archivos. La detección lee solo la carpeta autorizada y resume lenguajes, tecnologías con evidencia (confirmadas o probables), gestores, manifiestos, archivos de bloqueo, configuraciones, bases de datos, servicios, pruebas, carpetas, Git con rama y commit, tamaño y archivos relevantes. Reconoce proyectos multilenguaje y monorepos, aplica exclusiones por proyecto durante la sesión, respeta `.gitignore` y excluye por defecto `node_modules`, `target`, `vendor`, `dist` y cachés. Usa caché incremental por archivo, límites de profundidad, entradas, carpetas y tamaño, y admite cancelación. Nunca ejecuta scripts, binarios ni comandos del proyecto. [Decisiones de arquitectura](ARCHITECTURE.md).

La raíz y sus componentes deben ser reales (sin enlaces simbólicos), se rechazan enlaces duros, archivos especiales y cambios de punto de montaje, y solo se lee `.git` como directorio. Exclusiones y caché no se persisten entre ejecuciones. No se leen `.gitignore` de directorios padre fuera de la raíz. Las auditorías siguen vacías.

Si no se puede aplicar íntegramente un `.gitignore`, se omite ese subárbol y se indica que los resultados son parciales. Límites: 32 niveles, 50 000 entradas, 5 000 carpetas, 512 KiB por manifiesto o configuración y 32 MiB de lectura por detección. El tamaño mostrado suma los archivos incluidos, no los bytes leídos. Una cancelación al cambiar de raíz conserva la última caché válida.

Las configuraciones vacías de Angular, Tauri o Docker solo aportan indicios. Se confirma la tecnología con dependencias declaradas o con contenido estructurado reconocible. Compose reconoce servicios en bloques, no expande variables ni interpreta todo YAML. La detección de monorepos es heurística: reconoce espacios de trabajo, varios directorios de paquetes o un manifiesto en la raíz y otro del mismo tipo en un subdirectorio.

## Verificación de fase 04 · macOS Monterey 12.7.6 Intel

- `npm run lint`, `npm run typecheck` y `npm run build` correctos.
- `cargo fmt --all --check`, `cargo test --workspace --locked` (35 pruebas), `cargo clippy --workspace --all-targets --locked` y `cargo build --locked -p aegislab --features custom-protocol` correctos. El único aviso es el campo `authors` sin usar.
- Fixtures temporales para Rust, Tauri, Swift, PHP, Laravel, React, Vite, Node.js, Express, Vue, Angular, Python, Django, Flask, Java, C, C++, Docker y web tradicional. Regresiones: `.gitignore` incompleto, enlaces, límites de lectura y servicios, rutas con espacios finales, monorepos, caché incremental, cancelación al cambiar de proyecto y conservación de archivos al retirar el registro.

### Verificación nativa anterior a estos últimos ajustes

- Dos ejecuciones de Tauri con HOME e identificador aislados y un script temporal con permiso adicional de cierre solo en el entorno de prueba. Interfaz de producción a 720×520: alta, edición, exclusiones, selección y detección de un proyecto de prueba con React/Vite, Rust, `.gitignore`, Git en rama `phase4`, monorepo y caché reutilizada; idiomas detectados sin falsos positivos, enlace simbólico no recorrido, retirada sin borrar fixtures y ancho sin desbordamiento. La compilación final no incorpora la instrumentación.
- Pendiente: Windows, Apple Silicon, Safari 15 original y un proyecto real grande. No se generaron instaladores.

## Histórico · Fase 03

Persistencia local en SQLite y asistente de primera ejecución bilingüe, sin conexión, cuentas ni claves. Preferencias y registro de proyectos autorizados en la base de datos de la aplicación; Configuración importa/exporta JSON, restaura valores iniciales, crea copias y vacía la caché. En la fase 03 no se leían archivos de proyectos. Se verificaron migraciones y recuperación ante corrupción, copias, rotación de logs y dos ejecuciones reales con reapertura conservando datos. [Esquema y recuperación](DATABASE.md). Pendiente entonces: Windows, Apple Silicon, Safari 15, VoiceOver y permisos de Documentos; no hubo instaladores.

## Histórico · Fase 02

Interfaz en React, TypeScript, Tailwind CSS y Lucide. Inicio, Proyectos y Configuración operativos; las otras 14 secciones indican «No disponible», sin motores ni resultados simulados. El registro solo duraba la sesión. [Decisiones visuales](ARCHITECTURE.md). Verificada en WKWebView a 1100×720 y 720×520; pendiente Safari 15, Apple Silicon y Windows.
