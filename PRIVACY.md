# Privacidad
La candidata `1.0.0-rc.1` no adjunta artefactos ni publica datos. La ausencia de telemetría no significa que servicios externos no reciban datos cuando se confirman las consultas descritas abajo.
En **Bases de datos**, el JSON de metadatos se valida localmente y no se guarda en el historial. Se conservan el modo, motor, número de tablas y resultados, que pueden revelar relaciones entre tablas, restricciones y configuraciones mediante posiciones numéricas. El informe JSON omite el nombre y la ruta del proyecto. El laboratorio solo utiliza datos sintéticos.

En **API y comunicaciones**, los documentos se procesan localmente. El historial y las exportaciones incluyen rutas, métodos, nombres de campos y restricciones. Usa identificadores ficticios: una ruta o un nombre pueden revelar datos privados. No se guarda el documento original ni se envía a un servidor.

No hay telemetría. Preferencias, rutas de proyectos e historial de auditorías se guardan en SQLite local y pueden aparecer en las copias de seguridad. El análisis SCA sin conexión no crea un cliente de red.

**Actualizar datos públicos** requiere confirmación en cada ocasión. OSV recibe ecosistema y nombre del paquete (en Swift, URL de GitHub). Los registros npm, crates.io, PyPI y Packagist reciben nombres para consultar versiones y licencias. GitHub Advisory Database y NVD pueden recibir identificadores GHSA y CVE para completar la gravedad. Los servicios ven la IP del cliente. Los nombres pueden revelar dependencias privadas: usa el modo sin conexión si no tienes permiso para compartirlos. No se envían código, archivos, rutas locales, versiones instaladas ni credenciales del proyecto.

La caché separada de SCA conserva resultados por huella de paquete y versión, compartidos entre proyectos locales. No es anónima: se pueden contrastar nombres conocidos con las huellas. No se incluye en las copias de la base principal. Vaciar la caché elimina estos datos y el SBOM en memoria. Los SBOM descargados contienen nombres y versiones y quedan bajo tu control.
