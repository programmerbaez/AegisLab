# Modelo de seguridad inicial
Hasta la fase 02 no se ejecutan auditorías, procesos externos ni accesos a proyectos. IPC limitado a estado y preferencias; CSP de recursos locales; no plugins de shell o archivos, no endpoints remotos. SQLite guarda solo preferencias no sensibles. Las rutas introducidas para el registro permanecen en memoria en la interfaz y no autorizan acceso al disco. Los logs son de consola; no hay telemetría.

El aislamiento de futuras auditorías, restricciones de red y control de recursos todavía no existen. Deben diseñarse y probarse antes de ejecutar pruebas dinámicas. No considerar esta base una auditoría de seguridad certificada.
