# Roadmap
01. Arquitectura (compilación local verificada en Monterey Intel)
02. Interfaz profesional (implementada)
03. Persistencia avanzada y asistente (implementados; [esquema y recuperación](DATABASE.md))
04. Detector universal (implementado)
05. Orquestador (implementado; [contrato de motores](SCANNER_DEVELOPMENT.md))
06. [Seguridad y alcance](SECURITY_MODEL.md) (barreras implementadas; ejecución dinámica bloqueada sin sandbox nativo verificado)
07. SAST (parcial: revisión léxica de calidad integrada; sin detección de vulnerabilidades)
08. Secretos y configuración (implementada; historial local opcional limitado a objetos sueltos)
09. [SCA](PROJECT_STATUS.md) (implementada: inventario, avisos públicos opcionales, caché local y CycloneDX)
10. [DAST local](PROJECT_STATUS.md) (parcial: regresiones en memoria; servidores reales y TLS bloqueados)
11. [Autenticación y permisos](PROJECT_STATUS.md) (laboratorio sintético en memoria; sin servicios reales)
12. [API y comunicaciones](PROJECT_STATUS.md) (contratos JSON y regresiones sintéticas; sin transporte real)
13. [Bases de datos](PROJECT_STATUS.md) (metadatos SQLite, PostgreSQL y MySQL; laboratorio SQLite en copias sintéticas)
14. Fuzzing
15. Rendimiento
16. Escritorio (parcial: heurísticas estáticas sobre raíces locales registradas; sin análisis de binarios ni firma nativa)
17. Integraciones (parcial: evaluación y catálogo; gestores de componentes y adaptadores pendientes de aislamiento nativo verificado en Fase 06)
18. IA opcional — plantilla local basada en hallazgos con vista previa, consentimiento y sanitización; adaptadores/proveedores y credenciales pendientes de contratos verificados y almacenamiento nativo seguro.
19. Informes (parcial: formatos JSON/Markdown/HTML/XML/CSV/SARIF, filtros y exportación local; puntuaciones, gráficas, historial y PDF directo pendientes; [alcance actual](REPORTS.md))
20. Regresiones y CI/CD (parcial: comparación pairwise de hallazgos y checks multiplataforma; Git local, CLI, incrementales, gates y tendencias históricas pendientes; [estado](PROJECT_STATUS.md#fase-20--comparación-de-auditorías-y-ci-parcial))
21. Autoauditoría (parcial: revisión de código/dependencias y corrección de fuga en exportación; ejecución, medición runtime, Monterey/Windows y aprobación para distribución pendientes; [informe](SELF_AUDIT.md))
22. Distribución (candidata `1.0.0-rc.1`; paquetes macOS Intel y cruce arm64 compilados localmente, sin firma/notarización. Pendientes ejecución en Apple Silicon, Windows, validación de instaladores y ciclos de actualización/recuperación; no aprobada para distribución.)
