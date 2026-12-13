# Modelo de seguridad inicial
La fase 01 no ejecuta auditorías, procesos externos ni acceso a proyectos. IPC limitado a estado y preferencias; CSP de recursos locales; no plugins de shell o archivos, no endpoints remotos. SQLite guarda solo preferencias no sensibles. La UI no recibe rutas privadas ni secretos. Los logs son de consola; no hay telemetría.

El aislamiento de futuras auditorías, restricciones de red y control de recursos todavía no existen. Deben diseñarse y probarse antes de ejecutar pruebas dinámicas. No considerar esta base una auditoría de seguridad certificada.
