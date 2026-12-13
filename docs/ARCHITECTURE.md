# Arquitectura
`src/` contiene presentación React, estilos y contrato IPC. `src-tauri/` compone la aplicación, resuelve rutas del sistema, gestiona archivos y expone comandos específicos. `crates/core/` contiene modelos, errores y almacenamiento sin dependencia de Tauri.

Flujo: React → invoke tipado → comandos Rust → Store → SQLite. El Store serializa acceso mediante Mutex; la configuración utiliza un único registro y migraciones transaccionales. La base se crea en el directorio de datos de la aplicación. No hay acceso a proyectos ni red desde el núcleo.

Los motores se incorporarán como crates independientes; sus contratos se definirán en fase 05 y sus restricciones en fase 06. No se crean crates vacíos que aparenten funcionalidad.

## Interfaz y almacenamiento · Fase 03

El escritorio carga estado, preferencias, proyectos y rutas gestionadas antes de mostrar el asistente o Inicio. Un fallo no equivale a una instalación nueva. El asistente mantiene un borrador hasta finalizar. En navegador solo se conservan datos durante la sesión; no se emula el núcleo.

`database.rs` coordina las transacciones y los repositorios `projects.rs` y `settings.rs`; `snapshots.rs` valida, publica y recupera copias. El registro guarda nombre y ruta sin inspeccionar el proyecto ni conceder acceso a su contenido. Las auditorías siguen vacías. El IPC de mantenimiento no admite destinos arbitrarios. [Esquema y ciclo de vida](DATABASE.md).

### Decisiones visuales

- Tipografía del sistema y superficies neutras. El azul identifica selección y acciones principales, el verde indica disponibilidad comprobada y el rojo señala errores o acciones destructivas. Los estados incluyen texto.
- Barra lateral agrupada por tarea y plegada inicialmente por debajo de 900 px. La barra superior mantiene el contexto, el tema y las notificaciones a la vista. El contenido y la navegación se desplazan de forma independiente.
- Tailwind para composición, variables CSS para color y SVG para el escudo y los iconos Lucide. Se evita fijar la escala de píxeles del dispositivo. El modo automático escucha cambios del sistema y `prefers-reduced-motion` elimina las transiciones.
- Diálogos con foco contenido, cierre por Escape y retorno al control de origen o al contenido. Los avisos se anuncian y quedan disponibles en la sesión (últimos 20).
