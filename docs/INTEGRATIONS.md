# Integraciones externas · evaluación de Fase 17

Estado común: AegisLab no tiene un lanzador externo verificado (`docs/SECURITY_MODEL.md`, § Recursos, procesos y parada). La compatibilidad indicada es la que publica cada proyecto, no validación de AegisLab en Monterey/Windows. No se descargó, instaló, ejecutó ni redistribuyó ninguna herramienta. Arquitecturas, recursos y formatos pueden variar por versión/distribución; cuando la fuente no los fija aquí se indica «por verificar», no se infiere compatibilidad. El panel reconoce presencia solo en rutas conocidas de Unix para Gitleaks, OSV-Scanner, cargo-audit, Semgrep, cargo-deny, Trivy, k6 y cargo-fuzz. No recorre PATH, no verifica versiones y no detecta ZAP/Playwright ni binarios Windows; detección no equivale a compatibilidad.

| Herramienta | Licencia / plataformas publicadas | Dependencias y recursos relevantes | Salidas / aislamiento | Redistribución y estado |
|---|---|---|---|---|
| Gitleaks | MIT; releases macOS y Windows. Arquitecturas/versiones mínimas: por verificar. | Binario; consumo no especificado aquí. | CLI (JSON/SARIF disponibles según versión); lectura de archivos/Git; sin red en modo directorio. | Posible con avisos MIT y revisión de artefacto; prioritario, adaptador pendiente. |
| OSV-Scanner | Apache-2.0; releases macOS y Windows. Arquitecturas: por verificar. | Binario; DB/cache puede requerir red salvo modo offline y base previa. | JSON/SARIF según versión; lectura de manifiestos; aislar red y limitar salida. | Posible con avisos Apache; prioritario, adaptador pendiente. |
| cargo-audit | MIT o Apache-2.0; plataforma condicionada a toolchain Rust. Arquitecturas: por verificar. | Rust/cargo; consulta/actualización de advisory DB puede usar red. | JSON; análisis de Cargo.lock. | Posible con avisos y revisión de dependencias; prioritario, pero duplicaría cobertura OSV existente. |
| Semgrep | LGPL-2.1; instalación oficial macOS/Linux; Windows nativo no verificado. Arquitecturas: por verificar. | Distribución Python/paquetes; reglas y operación pueden consumir memoria/CPU apreciables. | JSON/SARIF; reglas pueden ser código y requieren control de red/archivos. | Revisar obligaciones LGPL, dependencias y reglas; pendiente. |
| OWASP ZAP | Apache-2.0; aplicación Java; Monterey/Windows y arquitecturas según JRE soportado, por verificar. | Java no incluido; servidor dinámico y consumo alto/variable. | JSON, XML, HTML y Automation Framework; tráfico activo y superficie de plugins. | No redistribuir antes de revisar componentes/plugins; bloqueado por aislamiento/red. |
| cargo-deny | MIT o Apache-2.0; binarios macOS y Windows publicados; arquitectura exacta por versión. | Binario Rust; consumo no publicado. | Salida humana/JSON según versión; lectura de manifests/lockfiles, sin necesidad intrínseca de target. | Posible con avisos; pendiente, solapamiento parcial con SCA interno. |
| Trivy | Apache-2.0; releases macOS/Windows; arquitecturas por versión. | Binario y bases de vulnerabilidades; descarga/actualización de DB puede requerir red y almacenamiento. | JSON/SARIF; puede inspeccionar filesystem, repositorios, imágenes y secretos. | Posible sujeto a avisos/dependencias/DB; pendiente. |
| k6 | AGPL-3.0; binarios macOS/Windows; arquitecturas por versión. | Binario; runtime de scripts y recursos altos según carga. | JSON, CSV y formatos de métricas según salida; genera tráfico activo. | Distribución/uso requiere revisión AGPL; bloqueado, no apropiado como escáner de solo lectura. |
| cargo-fuzz | MIT o Apache-2.0; Unix-like; Windows no establecido por fuente citada. Arquitecturas compatibles dependen de LLVM. | Rust nightly, cargo-fuzz, LLVM/libFuzzer y compilador C++; CPU/memoria variables. | Corpus/crashes; compila y ejecuta el código objetivo. | Revisar avisos/toolchain; bloqueado hasta aislamiento fuerte y presupuestos duros. |
| Playwright | Apache-2.0; navegadores publicados para macOS/Windows; arquitecturas/deployment mínimo por navegador, por verificar. | Node/runtime y navegadores descargables de gran tamaño; consumo alto. | Reportes/JSON, traces y capturas; lanza navegadores con acceso potencial a red/archivos. | Revisar Playwright y licencias/redistribución de cada navegador por separado; bloqueado. |

## Decisión y barreras

Prioridad de evaluación: Gitleaks, OSV-Scanner, cargo-audit. No se instalarán de forma predeterminada ni se ejecutarán hasta completar aislamiento. La detección de instalaciones, si se habilita después, debe limitarse a rutas conocidas y no ejecutar `--version`; la versión solo será fiable tras una operación explícita con entorno confinado. No hay hoy gestor funcional de descarga, integridad, instalación, actualización, cancelación o desinstalación.

Antes de ejecutar cualquier integración: comprobar propiedad/autorización del proyecto y plan aprobado, argumentos estructurados sin shell, parser acotado con fixtures, deduplicación por motor/regla/ubicación, red denegada salvo permiso literal de loopback, filesystem de solo lectura para el target, entorno sin secretos, cuotas efectivas por plataforma y terminación/recolección de todo el árbol. Acreditar estas propiedades nativamente en Monterey Intel y Windows 10 antes de habilitar; los dobles existentes no bastan. ZAP, k6 y Playwright requieren perfiles activos; cargo-fuzz ejecuta código objetivo. Bloquear modos no limitables.

Fuentes oficiales:

- ZAP: [licencia](https://github.com/zaproxy/zaproxy/blob/main/LICENSE), [requisitos](https://www.zaproxy.org/docs/desktop/start/system-requirements/).
- Semgrep: [licencia](https://github.com/semgrep/semgrep/blob/develop/LICENSE), [instalación](https://semgrep.dev/docs/getting-started/installation).
- Gitleaks: [licencia](https://github.com/gitleaks/gitleaks/blob/master/LICENSE), [instalación](https://github.com/gitleaks/gitleaks#install).
- OSV-Scanner: [licencia](https://github.com/google/osv-scanner/blob/main/LICENSE), [instalación](https://google.github.io/osv-scanner/installation/), [modo offline](https://github.com/google/osv-scanner/blob/main/docs/offline-mode.md).
- cargo-audit: [licencia](https://github.com/RustSec/rustsec/blob/main/cargo-audit/LICENSE), [instalación](https://rustsec.org/).
- cargo-deny: [licencia](https://github.com/EmbarkStudios/cargo-deny/blob/main/LICENSE), [CLI](https://embarkstudios.github.io/cargo-deny/).
- Trivy: [licencia](https://github.com/aquasecurity/trivy/blob/main/LICENSE), [instalación](https://trivy.dev/latest/getting-started/installation/).
- k6: [licencia](https://github.com/grafana/k6/blob/master/LICENSE), [instalación](https://grafana.com/docs/k6/latest/set-up/install-k6/).
- cargo-fuzz: [licencia](https://github.com/rust-fuzz/cargo-fuzz/blob/main/LICENSE), [prerrequisitos](https://rust-fuzz.github.io/book/cargo-fuzz.html).
- Playwright: [licencia](https://github.com/microsoft/playwright/blob/main/LICENSE), [requisitos](https://playwright.dev/docs/intro#system-requirements), [navegadores](https://playwright.dev/docs/browsers).
