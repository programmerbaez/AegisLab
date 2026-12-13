# AegisLab — reglas de desarrollo
- Rust + Tauri 2, React/TypeScript, SQLite; macOS 12+ y Windows 10+ como objetivos. Priorizar Monterey Intel.
- Mantener núcleo independiente de la UI; IPC tipado y permisos mínimos. No añadir dependencias sin justificar compatibilidad y licencia.
- Solo proyectos locales autorizados; lectura por defecto. Ninguna prueba dinámica hasta implementar y verificar aislamiento y alcance en fase 06.
- No ejecutar comandos procedentes de proyectos o IA; no enviar datos privados sin consentimiento.
- Núcleo sin IA ni herramientas externas obligatorias; ninguna telemetría predeterminada.
- Ejecutar pruebas, formato, comprobación de tipos y compilación cuando el entorno lo permita. No declarar éxito no verificado.
- Actualizar PROJECT_STATUS, ARCHITECTURE, COMPATIBILITY y ROADMAP según corresponda. No publicar ni hacer commits sin autorización.
