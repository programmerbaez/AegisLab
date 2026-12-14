# Compatibilidad
## Distribución · candidata 1.0.0-rc.1

Objetivos: macOS 12+ Intel/Apple Silicon y Windows 10+ x64; Windows ARM64 solo tras verificación. En Monterey 12.7.6 Intel se generaron `.app`/ZIP/DMG x86_64 y se compiló cruzado el objetivo arm64; `vtool` indica minos 12.0 y SDK 13.1, pero arm64 no se ejecutó en hardware Apple Silicon. El Mach-O Intel es x86_64 y el ARM es arm64. Los seis artefactos/archivos regulares de cada paquete verifican sus SHA-256. No se validó ejecución, instalación ni actualización. La app está sin firma/notarización. Windows PowerShell/MSI/NSIS y WebView2 no se probaron. Un intento de cruce Windows en macOS falló antes de compilar: Tauri CLI no admite el target `nsis` en este host. La candidata no es estable ni está aprobada para distribución.
Fase 17: evaluación de herramientas externas, sin ejecución, descarga ni instalación. La compatibilidad por herramienta no se ha validado en Monterey/Windows; arquitectura, dependencias nativas y formatos dependen de la versión y distribución. No se redistribuyen binarios. Véase [matriz de integraciones](INTEGRATIONS.md).
Fase 16 (parcial): no añade dependencias, permisos de WebView ni procesos auxiliares. Usa el recorrido multiplataforma existente; no incluye verificación de firma nativa ni adaptadores específicos de macOS/Windows. La compatibilidad del analizador no implica que sus heurísticas se hayan validado en esas plataformas.
Fase 15: `sysinfo` 0.40.5 (dependencia directa; MSRV 1.95) toma CPU y memoria del proceso actual en un workload sintético en memoria; Tokio existente coordina tareas. `cargo check` para `x86_64-apple-darwin` pasó en el entorno actual; no acredita deployment mínimo ni prueba nativa en macOS Monterey. Hilos y disco se reportan como no medidos (`null`); no se añaden permisos ni tráfico de red.
Fase 13: se reutilizan `rusqlite` con `backup` y SQLite integrado, `tempfile` y `libc`, sin dependencias o permisos adicionales. El laboratorio en disco requiere aislamiento verificado en macOS; Windows queda limitado al modo de metadatos hasta validar permisos privados. PostgreSQL y MySQL no requieren clientes ni servidores instalados.

Fase 12: importación JSON con `serde_json` y servidor sintético en memoria. Sin dependencias, permisos ni migraciones adicionales. Exportación mediante descarga Blob del WebView; pendiente de comprobación interactiva y validación en Windows.

Fase 11: `base64` 0.22.1, ya en Cargo.lock, se declara directamente para Base64url sin relleno de JWT. Rust multiplataforma, licencia MIT o Apache-2.0; se reutiliza `ring` para HMAC. Sin servicios, permisos ni bibliotecas del sistema adicionales. Windows sin validación nativa.

Fase 10 parcial: laboratorio en memoria sin dependencias ni permisos nuevos. macOS y Windows mantienen bloqueadas las pruebas contra servicios reales. Sin verificación nativa en Windows.

Fase 09: `semver` 1.0.26 y `chrono` 0.4.46 (ya bloqueadas) para rangos y fechas UTC; `ureq` 3.5.2 (Rust 1.85+, sin características predeterminadas, con rustls) para HTTPS bloqueante en el hilo de trabajo. Las tres son MIT o Apache-2.0 y multiplataforma. No requieren OpenSSL del sistema, intérpretes, gestores de paquetes ni permisos nuevos del WebView. Validación nativa en Windows pendiente.

Fase 08: dos dependencias ya bloqueadas pasan a uso directo del núcleo: `ring` 0.17.14 (Apache-2.0 e ISC) para HMAC y aleatoriedad del sistema, y `flate2` 1.1.11 (MIT o Apache-2.0) para zlib de objetos Git sin ejecutables. Ambas admiten macOS Intel y Windows; los bits de permisos POSIX solo se evalúan en Unix. No se requiere Git instalado.

Fase 07 parcial: se reutilizan `regex` y la biblioteca estándar sin cambios en los lockfiles. Para estas siete comprobaciones léxicas no se incorporaron Tree-sitter ni gramáticas nativas adicionales. No se verificó su compatibilidad ni se ofrece análisis sintáctico completo.

Fase 06: sin dependencias nuevas. macOS utiliza `fstatfs` y Mach para localidad de volumen y memoria residente. Windows utiliza `GetDriveTypeW`, `GetFinalPathNameByHandleW` y `K32GetProcessMemoryInfo`; pendiente de validación nativa. No se habilitan copias de prueba en Windows sin DACL privada. En otros sistemas no se autoriza una raíz si no se puede verificar su localidad. Ninguna plataforma habilita procesos de prueba.

Fase 05: `tokio` 1.54.2 (MIT, Rust 1.85+) proporciona el runtime compartido con Tauri, semáforos, temporizadores y trabajadores bloqueantes. `uuid` 1.18.1 (MIT o Apache-2.0, Rust 1.63+) genera identificadores v4 de planes y trabajos sin servicio externo. Ambos ya estaban en `Cargo.lock`, son multiplataforma y pasan a dependencias directas del núcleo. No hay plugins ni paquetes web nuevos.

Fase 03: `rusqlite` 0.32.1 (MIT) usa SQLite integrado (dominio público) y su API `backup`; no requiere instalar SQLite. `tempfile` 3.17.1 (MIT o Apache-2.0, Rust 1.63+) permite nombres exclusivos y publicar copias en el mismo volumen, con soporte macOS y Windows. Tauri reutiliza `serde` y `serde_json` (MIT o Apache-2.0) ya presentes para contratos tipados y exportación. No se añadieron paquetes web ni plugins.

Fase 04: `cap-std` y `cap-fs-ext` 3.4.5 (MIT o Apache-2.0) abren directorios sin seguir enlaces; `ignore` 0.4.23 (Unlicense o MIT) aplica `.gitignore`; `regex` 1.13.2 y `toml` 0.8.23 (MIT o Apache-2.0) leen manifiestos; `libc` 0.2.191 (solo Unix) abre sin bloqueo. Se compilan con el toolchain del proyecto y no añaden paquetes web ni plugins de Tauri.

Objetivos: macOS 12+ Intel y Apple Silicon; Windows 10+ x64; ARM64 adicional. Tauri fija macOS 12.0 como mínimo. Vite apunta a Safari 15 y Chrome 100; Browserslist aplica los mismos mínimos a Autoprefixer. Los diálogos usan ARIA y gestión explícita de foco, sin depender de `showModal()` ni `inert` en las primeras versiones de Monterey.

Lucide React 0.468.0 (ISC, con partes de Feather bajo MIT) admite React 18 y proporciona SVG escalables sin fuentes ni servicios externos. ESLint 10, @eslint/js y typescript-eslint (MIT) solo intervienen en desarrollo: permiten comprobar TypeScript y JSX con Node 22.13+ de la rama 22. Conservar `package-lock.json` y `Cargo.lock` para reproducir las versiones verificadas.

Comprobación local: macOS 12.7.6 Intel, Safari instalado 17.6, SDK 13.1. Se cargó `dist/` en WKWebView del sistema en 1100×720 y 720×520. El binario de desarrollo indica `minos 12.0` según `vtool -show-build`. No equivale a una prueba en Safari 15 original, Apple Silicon ni WebView2.

Referencias oficiales: https://v2.tauri.app/start/prerequisites/ ; https://v2.tauri.app/reference/config/ ; https://v2.tauri.app/reference/webview-versions/
