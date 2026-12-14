# Autoauditoría previa a distribución · Fase 21

## Conclusión

La revisión estática y las pruebas locales no demostraron una vulnerabilidad crítica explotable en el código revisado. Se corrigió una fuga de privacidad de severidad alta en exportaciones JSON anonimizadas. **AegisLab no queda aprobado ni certificado para distribución:** faltan validación nativa en Monterey y Windows objetivo, pruebas de instalación/actualización/recuperación, firma/notarización y mediciones reales de ejecución.

## Alcance y método

Revisión de los flujos de entrada/salida de React/Tauri y núcleo Rust: IPC y capacidades Tauri; política CSP; permisos y comandos; alcance de rutas, enlaces y archivos; procesos, aislamiento y cancelación; credenciales, IA e integraciones; informes; almacenamiento, copias y recuperación; dependencias, CI, empaquetado y documentación. Incluyó inspección de `src/reportExport.ts`, `src/Reports.tsx`, `src-tauri/src/main.rs`, `src-tauri/capabilities/main-local.json`, `crates/core/src/security.rs`, detección/recorrido, persistencia y configuración de compilación.

Se solicitó revisión independiente de seguridad del backend, privacidad/rendimiento del frontend e integridad de dependencias/distribución. No se conectó a servicios ni se consultaron bases de vulnerabilidades externas. La evaluación de dependencias confirma versiones fijadas e integridad del lockfile npm, pero no determina si las versiones tienen avisos actuales.

La [política de seguridad](SECURITY_MODEL.md) prohíbe ejecutar código de proyectos o realizar auditorías dinámicas hasta que se verifique aislamiento nativo. Por ello no se abrió la interfaz para escanear AegisLab, no se probaron proyectos/targets ni se lanzaron herramientas externas. Las pruebas de software ejecutadas abajo usan tests/fijaciones y no equivalen a pruebas dinámicas de targets.

## Hallazgos

### Corregido

1. **Alto — la exportación JSON podía revelar rutas pese a la anonimización.** Los metadatos incluían el plan y los resultados completos; exclusiones y errores podían conservar rutas u otros datos, mientras el modo anonimizador sustituía solo campos conocidos. `src/reportExport.ts` ahora genera los metadatos anonimizados desde una lista explícita de campos permitidos, excluye exclusiones, errores y datos de autenticación, y redacciona rutas locales reconocibles en campos de texto. Se añadieron pruebas que comprueban ausencia de rutas en metadatos y hallazgos, y que el modo no anonimizado conserva esos datos solo cuando se solicita explícitamente. La redacción no puede garantizar anonimización de toda cadena arbitraria: revisar antes de compartir.

### Pendientes / límites de distribución

2. **Bloqueador de distribución — plataformas, firma e instaladores sin validar.** La CI comprueba compilación en macOS 13 y Windows, pero no acredita macOS Monterey/Intel ni genera instaladores, firma/notarización, actualización o recuperación. No hay evidencia de instalación/ejecución en Monterey ni de ciclo nativo en Windows. Completar la matriz de plataformas, firmar/notarizar y probar instalación/actualización/reversión antes de publicar.

3. **Riesgo de privacidad — datos locales sin cifrar.** SQLite conserva preferencias, nombres/rutas de proyectos y resultados; copias opcionales en Documentos pueden ser sincronizadas por el sistema. Está documentado en `docs/SECURITY_MODEL.md` y `docs/DATABASE.md`. Proteger el equipo y sus copias; evaluar cifrado en reposo y su gestión de claves antes de afirmar protección ante acceso al disco.

4. **Cadena de suministro sin análisis de avisos en CI.** Los lockfiles fijan dependencias y npm comprueba integridad de paquetes; el workflow valida metadatos y árbol instalado, pero no ejecuta un análisis de vulnerabilidades/licencias. No se verificaron bases externas en esta auditoría. Ejecutar una revisión de advisories y licencias con fuentes aprobadas y registrar fecha/base antes de cada release.

5. **Rendimiento de informes no caracterizado bajo carga.** La pantalla carga los trabajos almacenados y renderiza las filas que coinciden sin paginación/virtualización. Una base con muchos hallazgos puede aumentar tiempo, memoria y DOM; no se reprodujo ni midió ese caso. Acotar/paginar si una prueba con datos máximos autorizados evidencia degradación.

6. **Observabilidad de errores incompleta en tareas secundarias.** Hay rutas que registran o ignoran fallos de limpieza/copia automática/eventos sin exponer una recuperación detallada (`src-tauri/src/main.rs`, funciones de cierre y emisión de eventos). No se confirmó pérdida de datos en las pruebas corridas. Revisar logs/estado de recuperación en fallos de disco y cierre real.

## Controles revisados

| Área | Resultado |
|---|---|
| Corrección, resultados y estados parciales | Comparación/regresión y exportación marcan cobertura incompleta; ausencia de hallazgos no equivale a garantía. |
| IPC, entradas y permisos | Comandos tipados y capacidad local sin permisos generales/plugins; CSP restrictiva revisada. |
| Rutas, enlaces y archivos | Núcleo valida localidad/identidad, limita recorrido y no sigue enlaces; Windows requiere validación nativa pendiente. |
| Procesos, cancelación e aislamiento | Lanzamiento externo permanece denegado. Supervisor solo tiene pruebas con dobles; no demuestra sandbox nativo. |
| Secretos, credenciales e IA | No se detectó canal de IA ni ejecución de herramientas; resultados pueden incluir rutas. Almacenamiento local no cifrado. |
| Persistencia, migraciones y recuperación | Esquema SQLite y recuperación/copia revisados; no se verificó corrupción inducida ni instalación/actualización real. |
| Dependencias y CI | Versiones fijadas; no hay análisis de advisories en workflow. CI no ejecuta auditorías dinámicas del repositorio. |
| Concurrencia, límites y recursos | Límites cooperativos de trabajo documentados; no hay medición de proceso bajo carga ni prueba de detención nativa de procesos hijos. |
| Errores y logs | No se encontró escritura deliberada de claves/valores de hallazgos en logs en las rutas inspeccionadas; algunos errores secundarios se descartan o solo registran. |
| Interfaz y distribución | Se revisaron filtros, informes, consentimiento y estados. No hubo prueba gráfica, Monterey/Windows local ni revisión de accesibilidad completa. |

## Pruebas y medidas observadas

- `npm run test:reports`: 2 pruebas aprobadas, incluyendo regresión de anonimización.
- `npm run lint`, `npm run typecheck`, `npm run build`: correctos.
- `cargo fmt --all -- --check`, `cargo test --workspace --offline --locked` (131 pruebas), `cargo clippy --workspace --all-targets --offline --locked`, `cargo check --workspace --offline --locked`: correctos. Clippy/check conservan el aviso existente de `workspace.package.authors`.
- `git diff --check`: correcto.
- Build web: JavaScript minificado 747.85 kB (223.67 kB gzip), CSS 22.08 kB (6.38 kB gzip), HTML 0.35 kB (0.26 kB gzip). Vite avisa que el chunk JS supera 500 kB.
- No se midieron inicio, RAM, CPU, I/O, tamaño de instalador/binario nativo ni consumo sostenido: no se lanzó la aplicación por la barrera de pruebas dinámicas de Fase 06. CI solo comprueba macOS 13/Windows, no valida ejecución en Monterey ni en equipos Windows.

## Decisión

La fuga identificada se corrigió y su caso tiene prueba automatizada. Mantener la distribución bloqueada hasta resolver/verificar los puntos 2–4 y hacer ensayos autorizados de carga, recursos, instalación, recuperación y plataforma. Esta revisión es evidencia limitada al alcance anterior; no demuestra ausencia de vulnerabilidades.
