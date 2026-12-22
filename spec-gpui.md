# AI Factory · Migración completa a GPUI

Propuesta para la rama `migration/tauri-to-gpui`. Referencia congelada en `c19e75897d0afc4025d5ca20386de1f731e4a576`, versión 0.17.0.

## Resultado esperado

Quien actualice AI Factory abre la misma aplicación en inglés, reconoce sus pantallas, encuentra sus cuentas y puede continuar trabajando sin reconfigurar nada. GPUI dibuja toda la interfaz en Rust. El único ejecutable de escritorio funciona con el motor local real sin Tauri, WebView, React, servidor HTTP local ni un proceso Node. Se retira también la previsualización web. La rama conserva el historial como referencia y vía de recuperación del código.

La migración no modifica las reglas de ejecución, los permisos, los contratos de los agentes ni el formato de los workflows. En caso de divergencia entre documentación y comportamiento, reproducir el caso en la revisión de referencia y registrar la decisión antes de cambiarlo.

## Contrato visual

Antes de borrar el cliente, generar una referencia reproducible desde el commit indicado. Usar cuentas y repositorios ficticios, reloj fijo, datos locales idénticos y la misma plataforma, escala y tamaño de contenido en ambas versiones. Archivar capturas y medidas con la revisión y el escenario. Las capturas históricas sirven de orientación si difieren de la revisión.

| Elemento | Referencia que debe reproducir GPUI |
| --- | --- |
| Ventana | AI Factory, icono actual, 1440 × 960 inicial, mínimo 1000 × 680. Fondo oscuro desde el primer fotograma. |
| Estructura | Barra lateral fija de 224 px lógicos, 192 hasta 1200 inclusive. Conservar orden, iconos, selección, cabecera, ruta, acciones, versión y estado del servicio. |
| Tipografía | Geist 400, 500, 600 y 700, base de 14 px. Conservar altura de línea, truncado, saltos y fuente de código. Empaquetar fuentes e iconos Phosphor con sus licencias. |
| Color | Fondo #181818, paneles y barras #1f1f1f, bordes #313131, texto #e4e4e2, acento #e76a30. Medir los colores finales de cada estado en el cliente actual. |
| Interacción | Reproducir densidad, radios, separación, scroll, cursor, hover, pulsación, deshabilitado, foco visible, selección y mensajes. Mantener el orden de tabulación, Escape, retorno del foco, portapapeles, edición con IME y navegación por teclado. |

Comparar las seis secciones y el detalle de run a 1000 × 680, 1440 × 960 y 1600 × 1000. Verificar además el cambio de ancho a 1200 y 1201 y el escalado 1× y 2× donde esté disponible. Incluir estados vacío, con datos, en carga, con error, borrador y diálogo según corresponda. Derivar los valores de los estilos calculados de `desktop/src/styles.css`, incluida la cascada oscura final.

**Criterio propuesto de aceptación visual.** Superponer capturas y adjuntar la diferencia por pantalla. Tolerar hasta 2 px lógicos en posición y tamaño de elementos principales, con colores planos iguales. Revisar por separado antialiasing, glifos y decoraciones del sistema. Enmascarar solo contenido variable identificado. Cualquier recorte nuevo, solapamiento, acción inaccesible, cambio de jerarquía o diferencia sin justificar impide cerrar la migración.

## Recorridos de aceptación

| Vista | Prueba con el motor conectado | Resultado exigido |
| --- | --- | --- |
| Overview | Arrancar sin cuentas, configurar una fuente, forzar una consulta y saturar la capacidad con ejecuciones simuladas. Abrir una alerta. | Métricas, capacidad global y por trigger, fuentes, atención pendiente y estado de consulta coinciden con el motor. La alerta abre el run correcto. |
| Runs y detalle | Cambiar rápidamente entre runs y pasos mientras llega salida. Cancelar, reintentar y borrar con confirmación. Simular un fallo de limpieza. | Se respetan orden, estados, snapshot, resultados, enlaces y restricciones de cada acción. El reintento crea otro intento. El fallo sigue visible y recuperable. |
| Workflows | Editar New issue, PR approved, Review requested y Release. Cambiar activación global y por perfil, paralelismo, agente, modelo, esfuerzo, acceso, prompt y JSON Schema. Guardar, reiniciar y descartar otro cambio. | Se conservan posiciones y valores, incluidas excepciones por perfil. Los cambios afectan a nuevos intentos. Un error de validación conserva el borrador. |
| Sources | Añadir, editar y quitar conectores. Probar identidad inválida, owners, autores, reviewers, alcance de revisión, prefijos y asignación de cuenta. | Cada perfil mantiene sus permisos. Un token vacío al editar conserva el existente. Un error no revela credenciales ni sobrescribe ajustes válidos. |
| Notifications | Crear, editar, desactivar y eliminar conectores Telegram y Google Chat. Variar filtros y simular entrega fallida y permiso nativo denegado. | Se aplican filtros y secretos guardados. Las entregas externas y los avisos del sistema son independientes. Un fallo no detiene el motor. |
| Settings | Editar General y Agents, concurrencia, intervalo, rutas CLI y arranque. Conectar Codex, abrir el navegador, consultar uso y modelos, retirar una cuenta ocupada e importar datos heredados. | Se mantienen restricciones y errores, incluidos catálogos no disponibles. Cancelar el selector no importa datos. El informe refleja el resultado. |

En todas las vistas, probar navegación con cambios pendientes, doble clic durante un guardado, fallo y reintento. Una actualización en segundo plano no debe sustituir un borrador, cambiar el foco ni devolver al usuario a otra selección.

### Editor visual

Implementar el lienzo directamente con GPUI. Reproducir la cuadrícula, tarjetas, puertos, curvas dirigidas, controles y panel inspector. Probar con ratón y trackpad el desplazamiento, zoom, encuadre, selección y arrastre a distintas escalas. El punto de conexión debe seguir al cursor incluso después de mover el lienzo.

Crear A → B y A → C, unir B y C en D, mover C y volver a abrir. Verificar posición y dependencias. Seleccionar una arista y eliminarla con Delete o Backspace. Esas teclas dentro de un campo solo editan texto. Probar Arrange, añadir y quitar nodos, referencias rotas, ciclos y schema inválido. Comparar distribución, encuadre y validaciones con la referencia. Bloquear mutaciones incompatibles durante el guardado.

## Integración nativa

Crear `crates/factory-desktop` dentro del workspace y mantener las capas de `context/factory`. Fijar la revisión de GPUI y validar pronto ventana, texto editable, lienzo, bandeja y empaquetado en cada destino. Una limitación de plataforma queda registrada como bloqueo de entrega. Conservar `factory-core` independiente de GPUI.

Abrir una sola instancia de `Factory` con un runtime Tokio de larga duración. Usar llamadas Rust tipadas y adaptadores del sistema. No ejecutar E/S bloqueante en el hilo de UI. Sustituir las 16 operaciones registradas en el host anterior con pruebas de éxito y error por operación.

| Operaciones de referencia | Responsabilidad |
| --- | --- |
| `get_settings`, `save_settings` | Leer el inicio automático real, validar, persistir y revertir el cambio del sistema si falla el guardado. |
| `get_agent_usage`, `get_agent_models`, `get_agent_accounts` | Mantener alcance por cuenta, estados de carga y recuperación. |
| `start_codex_login`, `open_codex_login`, `remove_agent_account` | Abrir solo la URL obtenida del motor para la cuenta solicitada y respetar los bloqueos de uso. |
| `get_snapshot`, `get_run_detail`, `get_logs` | Suscribirse antes de iniciar el motor. Descartar respuestas obsoletas, resincronizar tras pérdida de eventos y detener lectores al cambiar de paso. |
| `cancel_run`, `retry_run`, `delete_run`, `poll_now` | Propagar al motor una sola acción por intención y mostrar su resultado real. |
| `import_legacy` | Usar selectores nativos para configuración y base de datos. Conservar rutas opcionales y reporte. |

Leer logs por `next_offset` en bytes UTF-8. Probar caracteres multibyte, fragmentos vacíos, fin de archivo, reanudación, salida extensa y cambios de selección. Mantener proyección estructurada, copia, posición de lectura y ocultación de secretos.

### Ventana, proceso y datos

- Una segunda invocación restaura y enfoca la ventana existente. Cerrar la ventana la oculta. La bandeja mantiene contadores de activos y en cola, Open AI Factory y Quit AI Factory. Con `--background` no debe parpadear la ventana. Si falla la bandeja, mantener una vía visible de acceso y salida.
- Al salir desde la bandeja o el sistema, ejecutar `Factory::shutdown` una sola vez y esperar la limpieza de procesos. Probar dos solicitudes consecutivas con un agente activo y recuperación tras terminación inesperada.
- Preservar el identificador `dev.aifactory.desktop` y la carpeta homónima bajo `~/Library/Application Support`, `%APPDATA%` o `$XDG_DATA_HOME` con alternativa `~/.local/share`. Mantener `AI_FACTORY_DATA_DIR` únicamente en debug.
- Probar actualización desde una instalación anterior con datos sintéticos. Verificar SQLite, historial, logs, preferencias, referencias al almacén nativo, hogares Codex y registro de inicio automático sin duplicados. Si falla el acceso, informar al usuario y permitir reintento sin crear una instalación vacía sobre sus datos. No copiar secretos a fixtures, informes o capturas.

## Orden de ejecución y retirada

1. Congelar capturas y recorridos. Inventariar los 54 archivos Vitest y pruebas Rust del host. Asignar a cada caso una prueba sucesora o justificar su retirada si solo ejercita la vista previa o IPC eliminado.
2. Probar en vertical el arranque GPUI con datos aislados, Overview, eventos, edición de un nodo, bandeja y salida. Validar los tres destinos antes de completar las demás vistas.
3. Completar las vistas, adaptadores y pruebas. Transferir los recursos necesarios. Eliminar `src-tauri/`, el frontend web, plugins, permisos, scripts de construcción, dependencias y lockfiles obsoletos. No conservar una opción de compilación o ejecución alternativa con Tauri.
4. Actualizar workspace, comandos de desarrollo, `.ci/`, instaladores, README, PRODUCT, AGENTS y especificación principal. Sustituir la generación de paquetes y probar instalación limpia y actualización en macOS Apple Silicon (app/DMG), Windows x64 (NSIS) y Ubuntu 22.04 x64 (deb/AppImage).
5. Verificar desde un checkout limpio sin herramientas de Tauri ni Node. Adjuntar resultados por plataforma. Un destino sin verificar permanece pendiente.

## Evidencia para aceptar la rama

Ejecutar tras la retirada, con fixtures HTTP locales, almacén de pruebas y agentes falsos. No llamar a GitHub ni publicar cambios reales.

```sh
set -eu
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked -p factory-desktop
dependencies=$(mktemp)
trap 'rm -f "$dependencies"' EXIT
cargo tree --workspace --target all --all-features --locked --prefix none > "$dependencies"
if grep -Ei '^(tauri([_-][^ ]*)?|wry|tao) ' "$dependencies"; then exit 1; fi
```

Inspeccionar además manifiestos, lockfiles, scripts, artefactos y procesos de la app instalada. Las menciones históricas en documentación no son dependencias. Arrancar sin servidor de desarrollo, navegar, guardar, ejecutar un flujo de prueba hasta su resultado, cerrar, reabrir y salir. Verificar que no queda ningún proceso hijo.

La entrega requiere la matriz de pruebas migradas, comparativas de pantalla, registro de diferencias revisadas y resultados de los instaladores. Compilar por sí solo no demuestra paridad. Cualquier función ausente, dependencia residual o pérdida de datos bloquea la aceptación.

## Comprobaciones de la implementación

La referencia sigue disponible en el commit indicado arriba. La interfaz actual vive en `crates/factory-desktop/src/context/factory/`. Los comandos reproducibles están en [README](README.md#check-and-build). Las imágenes del modo `visual-tests` salen del renderizador de GPUI con datos aislados. El aviso de previsualización, los valores de conexión y los ejemplos de la versión web no forman parte del producto instalado.

### Correspondencia de pruebas

Los nombres abreviados identifican los 54 archivos Vitest de la referencia. La tabla distingue la cobertura del motor, las pruebas de componentes y la revisión visual. No implica equivalencia de todas las aserciones antiguas.

| Grupo anterior | Comprobación actual | Pendiente de comprobación manual |
| --- | --- | --- |
| app-live, live, ipc, dos archivos app-version, notice, notice-content, shell-notices | `native.rs`, `lifecycle.rs`, `startup.rs` y `visual_tests.rs`. El número de versión procede del paquete. Se comprueban instancia única, persistencia, navegación con borrador, restauración y salida. | Fallos de lectura durante una navegación y actualización instalada. |
| app-preview-notices, ipc-preview | Retirados con el cliente de navegador. | Ninguna vista previa en el producto. |
| domain, execution-capacity, forms, settings-general, settings-issue-comments, import, agent-settings | Pruebas de configuración, importación y concurrencia del motor. Capturas 5 y 9. Prueba de edición y descarte de un campo. | Selector de archivos y arranque real al iniciar sesión. |
| agent-usage, agent-usage-contract, agent-usage-dialog, agent-usage-shell, usage-window | `settings/usage.rs`, pruebas de proveedores del motor y captura 10 sin consultar CLI reales. | Autorización en navegador y cuentas externas. |
| flow-connections, flow-layout, workflow-activation, workflow-busy, release-workflow, agent-model-fields | `workflows/`, pruebas de validación del motor y capturas 2 y 11. El recorrido añade, conecta, desconecta, elimina y descarta un paso. | Arrastre físico, trackpad y edición con IME. |
| connector-picker, source-connector-dialog, source-connectors, sources, google-chat-notifications, notification-connector-dialog, notification-connectors, notification-filter-parity, notifications, notifications-live | `settings/connectors.rs`, `notifications.rs`, pruebas del motor con transportes locales y capturas 3, 4 y 6 a 8. | Permisos nativos y entrega a servicios reales. |
| needs-attention, overview-attention, overview-attention-live, overview-capacity, overview-sources | `runs/overview.rs`, casos de capacidad y revisiones del motor, captura 0. | Comparación con historial poblado durante una sincronización. |
| release-runs, run-deletion, run-deletion-live, run-step-order, run-step-order-live | `runs/detail.rs`, pruebas del motor de eliminación, publicación y reintentos, captura 1. | Confirmación de borrado y recuperación desde la ventana con runs reales. |
| log-preview, logs, run-log-entry, run-log-projection, run-log-viewer, run-logs-live | `runs/log.rs` y pruebas del motor de streaming. Se comprueban fragmentación, Unicode, JSON incompleto y eventos de herramientas. | Lectura, copia y desplazamiento de logs largos con un agente activo. |

La prueba de teclado usa el despachador de GPUI con un campo enfocado en una ventana nativa de macOS. El cierre con el botón rojo comparte la operación de ocultación. La prueba no genera eventos físicos del sistema. Los instaladores para Windows y Ubuntu requieren validación en esos sistemas. No se debe declarar equivalencia píxel a píxel a partir de las capturas.

## Integración de Azure DevOps en 0.18.0

La interfaz GPUI permite configurar la organización, el usuario, el PAT y los repositorios por proyecto en Sources. Cada proyecto puede asociarse a un repositorio de destino para Azure Boards. El motor Rust determina qué conectores aparecen en la activación del workflow y en la selección de agente por cuenta. Las preferencias guardadas se conservan cuando un conector deja de admitir un evento.

Overview y Runs distinguen los Work Items y las revisiones de Azure Repos. El detalle valida los enlaces al recurso original y a la PR publicada antes de abrir el navegador. La prueba visual 12 muestra el formulario de Azure DevOps con datos ficticios.
