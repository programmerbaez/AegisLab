# AegisLab
**Security & Reliability Testing Suite** · Andrés Báez · 1.0.0-rc.1 candidate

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
./build.sh intel
```

El script genera `.app`, `.zip` y `.dmg` bajo `release/macos/intel/`, genera avisos de licencia e integra sumas SHA-256 en `release/checksums/`. `./build.sh arm64` intenta compilar Apple Silicon desde macOS; `./build.sh all` intenta ambas arquitecturas. La compilación cruzada debe considerarse experimental hasta probar el artefacto en el dispositivo objetivo. La primera compilación requiere las herramientas de desarrollo y acceso a Internet; las personas usuarias de la aplicación no necesitan instalar Rust ni Node.js.

En Windows, abre PowerShell en el repositorio y ejecuta `.\build.ps1` desde un entorno de desarrollo con Rust MSVC, Node.js, npm y herramientas C++. El empaquetado requiere WebView2; los builds nativos deben validarse en cada arquitectura. Consulta [Compilación y distribución](docs/BUILD.md) antes de usar o compartir artefactos.

## Qué contiene
- Cargo Workspace con núcleo independiente y adaptador Tauri.
- React, TypeScript, Vite y Tailwind; interfaz inicial en español.
- IPC de estado, preferencias, registro, detección y mantenimiento; SQLite integrado con migraciones.
- Apariencia sistema/claro/oscuro y errores visibles.
- Iconos, licencia Apache-2.0 propuesta, documentación y scripts.

## Estado de validación
`1.0.0-rc.1` es una candidata, no una versión estable. Hay verificaciones locales documentadas, pero no acreditan preparación para distribución: siguen pendientes validación nativa de Monterey y Windows objetivo, firma/notarización y pruebas de instalación, actualización y recuperación. No se incluyen artefactos generados, binarios ni instaladores. Consulta [notas de versión](docs/RELEASE_NOTES.md), `docs/PROJECT_STATUS.md` y `docs/BUILD.md`.

Consulta `docs/PROJECT_STATUS.md` y `docs/BUILD.md` antes de continuar.
