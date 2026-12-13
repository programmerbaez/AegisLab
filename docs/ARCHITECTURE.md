# Arquitectura
`src/` contiene presentación React, estilos y contrato IPC. `src-tauri/` contiene composición nativa, resolución de rutas de datos y tres comandos. `crates/core/` contiene modelos, errores y almacenamiento sin dependencia de Tauri.

Flujo: React → invoke tipado → comandos Rust → Store → SQLite. El Store serializa acceso mediante Mutex; la configuración utiliza un único registro y migraciones transaccionales. La base se crea en el directorio de datos de la aplicación. No hay acceso a proyectos ni red desde el núcleo.

Los motores se incorporarán como crates independientes; sus contratos se definirán en fase 05 y sus restricciones en fase 06. No se crean crates vacíos que aparenten funcionalidad.
