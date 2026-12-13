# Compilación
Requisitos de desarrollo: Rust estable compatible con dependencias, Cargo, Node 22 compatible con el sistema, npm, SDK de macOS o herramientas MSVC C++ en Windows. En Windows verificar WebView2. Consultar https://v2.tauri.app/start/prerequisites/.

macOS: `./dev.sh` para desarrollo; `./build.sh` para .app nativa. No incluye firma ni notarización. Windows: `powershell -File build.ps1` para NSIS; no comprobado. Los scripts no instalan runtimes globales. La primera resolución necesita Internet. Los lockfiles generados deben conservarse en Git.

Verificación manual: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked`, `cargo test --workspace --locked`, `npm ci`, `npm run lint`, `npm run typecheck`, `npm run build`, abrir ventana y cambiar tema, cerrar y abrir para verificar persistencia. Usar Node 22.13+ de la rama 22 para ESLint 10. No ejecutar `cargo update` indiscriminadamente. Empaquetado DMG y compilación cruzada corresponden a fase 22.
