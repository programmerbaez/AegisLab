# AegisLab
**Security & Reliability Testing Suite** · Andrés Báez · 0.1.0

Aplicación de escritorio para auditorías locales autorizadas. Incluye inventario, [revisión estática de calidad](docs/SCANNER_DEVELOPMENT.md), secretos y [análisis de dependencias (Fase 09)](docs/PROJECT_STATUS.md). No instala ni ejecuta código del proyecto.

En **Dependencias**, elige un proyecto y pulsa **Analizar sin conexión**. Para contrastar las versiones con avisos públicos, selecciona **Actualizar datos públicos** y revisa [qué datos se envían](PRIVACY.md) antes de confirmar. Puedes filtrar el inventario y descargar el SBOM completo en formato CycloneDX JSON.

## Desarrollo en macOS Monterey (Intel)
Instala previamente Rust/Cargo, Node.js compatible (se propone Node 22), npm y las herramientas de desarrollo Xcode compatibles con Monterey. No se modifican configuraciones globales automáticamente.

```sh
chmod +x build.sh dev.sh scripts/bootstrap.sh
./dev.sh
```

Para construir la aplicación:

```sh
./build.sh
```

Resultado esperado: `release/macos/x86_64/AegisLab.app` (Intel). La primera ejecución de los scripts requiere Internet para resolver dependencias. Conserva los archivos `Cargo.lock` y `package-lock.json` que se generen y revísalos antes de publicar.

En Windows con Rust MSVC, Node.js, herramientas C++ y WebView2: `powershell -File build.ps1`.

## Qué contiene
- Cargo Workspace con núcleo independiente y adaptador Tauri.
- React, TypeScript, Vite y Tailwind; interfaz inicial en español.
- IPC de estado, preferencias, registro, detección y mantenimiento; SQLite integrado con migraciones.
- Apariencia sistema/claro/oscuro y errores visibles.
- Iconos, licencia Apache-2.0 propuesta, documentación y scripts.

## Estado de validación
Verificado en macOS Monterey 12.7.6 Intel: compilación Rust/Tauri, pruebas de núcleo y escritorio, y ejecuciones nativas de la interfaz. Pendientes Windows, Apple Silicon y Safari 15 original. No se incluyen binarios ni instaladores. No es una versión lista para distribución.

Consulta `docs/PROJECT_STATUS.md` y `docs/BUILD.md` antes de continuar.
