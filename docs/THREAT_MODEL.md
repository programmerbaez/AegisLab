# Modelo de amenazas · Fase 06

Se protegen archivos y datos originales, servicios locales, credenciales, recursos del equipo y decisiones de autorización. Se confía en el SO, el binario instalado y su catálogo compilado. Se consideran no fiables el proyecto y sus cambios concurrentes, los argumentos IPC, los destinos y redirecciones, la configuración ambiental y cualquier salida externa. El núcleo decide el alcance; la interfaz presenta y solicita la autorización.

| Amenaza | Barrera y comportamiento ante error |
| --- | --- |
| Sustituir una raíz o escapar mediante rutas, enlaces o montajes | Apertura por componente sin seguimiento, identidad de descriptor y volumen local. Rechazo de raíz distinta al aprobar o arrancar; omisión de entradas no seguras. |
| Reutilizar planes, cambiar parámetros o ejecutar instrucciones del proyecto | UUID consumible, generación de parada, revalidación y catálogo cerrado. Solo inventario y calidad compilados. Sin intérprete ni plugins de procesos o archivos. |
| Modificar datos, activar migraciones, contactar un servicio real | Inventario de lectura; sin ejecución, clientes ni conexiones a bases originales. Copia interna privada y limitada; si no se garantiza privacidad, se deniega. |
| Desviar tráfico, aprovechar proxies o reutilizar consentimiento externo | Destino literal exacto y validación de ambos extremos de redirección; solo sin proxy. Sin transporte, resolución DNS ni permisos compartidos con IA o actualizaciones. |
| Consumir memoria, bloquear trabajadores o dejar hijos vivos | Cola, plazas, lectura acotada, pausas y comprobación de memoria y plazos. Cancelación global persistente. Sin garantías de confinamiento y cierre de árbol se rechaza cualquier hijo. |
| Exponer datos en errores o persistencia | Logs de operación sin argumentos ni contenido, consultas parametrizadas, exclusiones de sesión. La base local y copias contienen metadatos privados; proteger la cuenta y el destino. |

## Riesgos residuales y condiciones de apertura

- Un directorio abierto no congela el árbol. Cambios durante una lectura pueden producir inventarios parciales. El SO puede sincronizar archivos locales o intervenir al resolver montajes. No se garantiza aislamiento frente a un administrador, una cuenta local ya comprometida o manipulación del binario, SQLite o el marcador de parada.
- La confirmación en la WebView no es una prueba criptográfica de presencia humana. Mantener CSP, revisar dependencias y no cargar contenido remoto. El registro de operaciones no es inmutable. La parada rige en la instancia activa y al reabrir, no es un mecanismo de coordinación entre instancias.
- Los presupuestos cooperativos no son cuotas del núcleo del SO. Un proceso ajeno podría consumir recursos o acceder a datos aunque se le asigne `localhost` y un temporal. Antes de permitir pruebas dinámicas hay que demostrar, por plataforma, denegación de acceso a originales, servicios y secretos, límites efectivos, control de red y terminación de todos los descendientes incluso al fallar el supervisor. Los dobles no acreditan esas propiedades.
- Evidencia automatizada: `detection::` (rutas, enlaces, copias y limpieza), `audit::` (aprobación, sustitución, cancelación y reinicio), `budget::` (presupuestos y reutilización del hilo) y `security::` (red, proxy, separación y supervisor). [Política concreta](SECURITY_MODEL.md).
