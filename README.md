# AegisLab
**Security & Reliability Testing Suite** · Andrés Báez · 0.1.0

Base de escritorio para auditorías locales autorizadas. Fase 01: código inicial implementado, compilación nativa pendiente. Todavía no incluye motores de auditoría.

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
- IPC de estado y preferencias; SQLite integrado con migración inicial.
- Apariencia sistema/claro/oscuro y errores visibles.
- Iconos, licencia Apache-2.0 propuesta, documentación y scripts.

## Estado de validación
No se han ejecutado Rust, Tauri ni pruebas de interfaz nativa: el entorno de generación Linux carece de Rust y acceso a npm. Las versiones directas están fijadas como candidatas, pero el grafo transitivo y los requisitos de SDK requieren validación. No se incluyen lockfiles ficticios ni binarios. No es una versión lista para distribución.

Consulta `docs/PROJECT_STATUS.md` y `docs/BUILD.md` antes de iniciar la fase 02.
