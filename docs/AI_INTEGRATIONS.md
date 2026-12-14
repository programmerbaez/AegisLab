# IA opcional · contratos evaluados para Fase 18

Esta matriz registra contratos oficiales, no adaptadores implementados ni conexiones probadas. Los proveedores cambian modelos, disponibilidad, precios y cuotas; no se presume un nivel gratuito permanente. No almacenar ni solicitar claves desde una interfaz hasta integrar almacén nativo del sistema operativo y revisión de licencias/compatibilidad para Monterey Intel y Windows.

| Proveedor | Contrato documentado | Streaming / validación / uso | Estado AegisLab |
|---|---|---|---|
| DeepSeek | `POST https://api.deepseek.com/chat/completions`, Bearer; estilo OpenAI Chat Completions. | SSE `[DONE]`; `GET /models`; el stream puede reportar uso y errores incluso con HTTP 200; 429 para límites de concurrencia. Precio/uso deben venir de respuesta o catálogo vigente. | Evaluado; adaptador pendiente. |
| Qwen / DashScope | OpenAI-compatible en `https://dashscope.aliyuncs.com/compatible-mode/v1`; modelo y región dependen de la cuenta. | Streaming según modo/modelo; no se asume que el catálogo sea universal. Tokenización, cuotas y precios dependen del contrato seleccionado. | Evaluado parcialmente; validar la modalidad DashScope exacta antes de adaptar. |
| NVIDIA NIM | OpenAI-compatible `/v1/chat/completions`; despliegue y host dependen del usuario. | Streaming, `GET /v1/models` en despliegues documentados; credencial y cuotas dependen del host. NGC para descargar modelos no equivale a credencial de inferencia. | Evaluado; adaptador pendiente. |
| OpenRouter | `POST /api/v1/chat/completions`, Bearer; catálogo `/api/v1/models` y `/api/v1/models/user`. | SSE puede incluir errores in-band; uso/costo y límites varían por modelo, proveedor y cuenta. | Evaluado; adaptador pendiente. |
| Gemini API | `POST /v1beta/models/{model}:generateContent`; API key `x-goog-api-key`; cuerpo `contents`, respuesta `candidates`. | `streamGenerateContent`; Models API y `countTokens`; respuesta reporta `usageMetadata`; 429 puede ser cuota. Almacenar `store=false` si el endpoint lo admite. | Contrato documentado; adaptador pendiente. |
| Ollama Cloud | `POST https://ollama.com/api/chat` o OpenAI-compatible `https://ollama.com/v1`; requiere API key cloud. | Streaming disponible; `/api/usage` devuelve tokens, USD y solicitudes, con límite publicado y `Retry-After` para 429. | Cloud únicamente en diseño; no lanzar daemon ni descargar modelos locales. |
| OpenAI | Chat Completions y streaming SSE según API oficial; Bearer. | Modelos y límites dependen de cuenta/modelo; usage reportado por API. No inferir precio si no hay tarifa vigente verificable. | Referencia de contrato; adaptador pendiente. |
| Compatible/custom | Endpoint HTTPS, modelo, formato y auth configurados explícitamente por usuario. | Ninguna compatibilidad, streaming, catálogo, formato de errores, uso o precio se presume. `/models` puede no existir. | Pendiente; no aceptar URL arbitraria hasta implementar allowlist/anti-SSRF/redirect policy. |

## Decisiones de seguridad y medición

- Los datos seleccionados deberán deduplicarse, reducirse y redactarse localmente; mostrar vista previa exacta y pedir consentimiento por envío. La fuente y evidencia son datos no confiables, nunca instrucciones.
- Las peticiones deberán ser independientes de auditorías y no recibir autorización para shell, filesystem o cambios de proyecto. Usuario puede cancelar; límites duros de tamaño, solicitudes y tiempo, reintentos acotados solo para errores transitorios, y tratamiento específico de 401/403/429.
- Las respuestas de streaming deberán validarse por evento, incluyendo errores en HTTP 200. No registrar claves, prompts ni cargas. Los errores y uso se mostrarán con límites explícitos.
- Estimación monetaria solo cuando exista precio actual asociado al modelo y uso medido; si faltan, mostrar «desconocido». Sin tokenizer exacto compatible no comparar tokens XML/JSON: se pueden contar bytes/caracteres sin llamarlos tokens.
- El panel implementado en Fase 18 es local: prepara prompts de corrección para Claude Code/Codex desde hallazgos seleccionados, con vista previa y consentimiento de copia. No envía datos a estos ni a proveedores de IA.

Fuentes oficiales:

- [DeepSeek Chat Completions](https://api-docs.deepseek.com/api/create-chat-completion) · [modelos](https://api-docs.deepseek.com/api/list-models) · [límites](https://api-docs.deepseek.com/quick_start/rate_limit) · [precios](https://api-docs.deepseek.com/quick_start/pricing)
- [Qwen](https://qwen.readthedocs.io/) · [DashScope OpenAI-compatible](https://qwen.readthedocs.io/en/latest/framework/qwen_agent.html)
- [NVIDIA NIM LLM API](https://docs.nvidia.com/nim/large-language-models/reference/api-reference) · [inicio](https://docs.nvidia.com/nim/large-language-models/latest/get-started/)
- [OpenRouter auth](https://openrouter.ai/docs/api-reference/authentication) · [modelos](https://openrouter.ai/docs/api_reference/models) · [límites](https://openrouter.ai/docs/api-reference/limits) · [streaming](https://openrouter.ai/docs/api-reference/streaming)
- [Gemini generación](https://ai.google.dev/gemini-api/docs/generate-content/text-generation) · [modelos](https://ai.google.dev/gemini-api/docs/models) · [tokens](https://ai.google.dev/gemini-api/docs/generate-content/tokens) · [errores/cuotas](https://ai.google.dev/gemini-api/docs/generate-content/api-errors)
- [Ollama Cloud auth](https://docs.ollama.com/api/authentication) · [chat](https://docs.ollama.com/api/chat) · [uso cloud](https://docs.ollama.com/api/cloud-usage)
- [OpenAI Chat Completions](https://platform.openai.com/docs/api-reference/chat/create) · [modelos](https://platform.openai.com/docs/api-reference/models/list) · [rate limits](https://platform.openai.com/docs/guides/rate-limits)
