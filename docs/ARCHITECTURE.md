# Arquitectura
`src/` contiene presentación React, estilos y contrato IPC. `src-tauri/` contiene composición nativa, resolución de rutas de datos y tres comandos. `crates/core/` contiene modelos, errores y almacenamiento sin dependencia de Tauri.

Flujo: React → invoke tipado → comandos Rust → Store → SQLite. El Store serializa acceso mediante Mutex; la configuración utiliza un único registro y migraciones transaccionales. La base se crea en el directorio de datos de la aplicación. No hay acceso a proyectos ni red desde el núcleo.

Los motores se incorporarán como crates independientes; sus contratos se definirán en fase 05 y sus restricciones en fase 06. No se crean crates vacíos que aparenten funcionalidad.

## Interfaz · Fase 02

La navegación es interna a React. Inicio y Proyectos comparten un registro en memoria de nombres y rutas declaradas por el usuario. Quitar una entrada no borra archivos. No se comprueba el contenido de las rutas ni se envían al núcleo. Al recargar se pierde el registro; la persistencia avanzada corresponde a la fase 03.

Solo la preferencia de tema se guarda en SQLite mediante el IPC existente. Fuera de Tauri, la apariencia se puede probar sin simular el estado del núcleo. No hay fuente de datos de auditorías: la interfaz distingue las funciones no disponibles de una lista vacía.

### Decisiones visuales

- Tipografía del sistema y superficies neutras. El azul identifica selección y acciones principales, el verde indica disponibilidad comprobada y el rojo señala errores o acciones destructivas. Los estados incluyen texto.
- Barra lateral agrupada por tarea y plegada inicialmente por debajo de 900 px. La barra superior mantiene el contexto, el tema y las notificaciones a la vista. El contenido y la navegación se desplazan de forma independiente.
- Tailwind para composición, variables CSS para color y SVG para el escudo y los iconos Lucide. Se evita fijar la escala de píxeles del dispositivo. El modo automático escucha cambios del sistema y `prefers-reduced-motion` elimina las transiciones.
- Diálogos con foco contenido, cierre por Escape y retorno al control de origen o al contenido. Los avisos se anuncian y quedan disponibles en la sesión (últimos 20).
