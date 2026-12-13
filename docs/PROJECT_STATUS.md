# Estado — Fase 03

Persistencia local y asistente implementados. En escritorio se guardan las preferencias y el registro autorizado de proyectos en SQLite. El asistente acepta español e inglés, no requiere conexión, cuentas ni claves. Incluye términos y privacidad, tema, destino de copias, límites de recursos y copia automática opcional. Configuración permite importar/exportar JSON, restaurar valores iniciales, crear copias y vaciar la caché. [Esquema, ubicación y recuperación](DATABASE.md).

No se leen los archivos de proyectos ni se ejecutan auditorías. Los límites solo se guardan. La base permanece en datos de aplicación; el destino configurable es para copias. La fase 04 no se ha iniciado.

## Verificación de fase 03 · macOS Monterey 12.7.6 Intel

- `npm run lint`, `npm run typecheck`, `npm run build` correctos.
- `cargo fmt --all --check`, `cargo test --workspace --locked` (10 pruebas del núcleo y 5 de escritorio), `cargo clippy --workspace --all-targets --locked` y `cargo build --locked -p aegislab --features custom-protocol` correctos. Se probaron migración y reversión, claves foráneas, corrupción y cuarentena, copias inválidas, versiones futuras, bloqueo, enlaces, limpieza acotada, rotación e intercambio JSON.
- Dos ejecuciones de Tauri con HOME e identificador aislados, interfaz de producción a 720×520 y un script de prueba temporal con permiso adicional de cierre solo en el entorno de prueba. Primera ejecución: selección de inglés, aceptación obligatoria, tema oscuro, rechazo de CPU inválida, CPU 31 %, memoria 1024 MiB, finalización y registro de un proyecto de prueba. Cierre normal y nueva ejecución: sin asistente, tema e idioma aplicados, límites y proyecto recuperados por IPC. Se probaron por IPC exportación, restauración de predeterminados, importación, limpieza y copia manual. Tras ambos cierres se verificaron `integrity_check`, preferencias y proyectos tanto en la base como en la copia local automática. La compilación final no incorpora la instrumentación.
- Pendiente: Windows, Apple Silicon, Safari 15 original, VoiceOver y permisos reales de Documentos en equipos con sincronización. No se generaron instaladores.

## Histórico · Fase 02

Interfaz implementada en React, TypeScript, Tailwind CSS y Lucide. Inicio, Proyectos y Configuración operativos. Las otras 14 secciones indican «No disponible». No hay motores, estadísticas ni resultados simulados. Las últimas auditorías se muestran como estado vacío.

En esa fase el registro solo duraba la sesión. Decisiones visuales y de accesibilidad en [ARCHITECTURE.md](ARCHITECTURE.md).

### Verificación en macOS Monterey 12.7.6 Intel

- Base de fase 01: `npm run build` correcto. Generados y revisados `package-lock.json` y `Cargo.lock`. La primera resolución Rust mezcló `tauri-build` 2.0.6 con `tauri-utils` 2.10.4 (E0061/E0308). Se fijaron en el lock las versiones de referencia de Tauri 2.3.1: utils 2.2.0, macros y codegen 2.0.5, runtime 2.4.0 y runtime-wry 2.4.1.
- Node 22.21.0: `npm run lint`, `npm run typecheck`, `npm run build` y `git diff --check` correctos. ESLint excluye artefactos generados de Vite y Cargo.
- `cargo test --workspace --locked`: 2 pruebas correctas (SQLite en memoria y rechazo de tema inválido). `cargo build --locked -p aegislab --features custom-protocol` y `cargo clippy --workspace --all-targets --locked`: código 0; único aviso de Cargo por `workspace.package.authors` sin usar.
- WKWebView del sistema, compilación de producción servida en loopback, 1100×720 y 720×520: se verificaron las 17 vistas, ancho sin desbordamiento horizontal, plegado, temas, notificaciones, rechazo de ruta relativa, alta y retirada con confirmación, foco, Tab y Escape. Se comprobó el error, reintento y carga con fallo IPC simulado fuera de la aplicación. Se revisó una captura a escala 2×.
- `cargo fmt --all --check` devuelve 1 por diferencias de formato ya presentes en los cuatro archivos Rust de la fase 01. No se reformateó código ajeno a la interfaz.
