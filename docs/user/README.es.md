# TeacherPlay – guía para el profesor

[English](../../README.md) · [Polski](README.pl.md) · **Español** · [Italiano](README.it.md) · [Français](README.fr.md) · [Deutsch](README.de.md)

TeacherPlay es un reproductor de grabaciones para clases de idiomas (Windows 10 y 11, 64 bits). Encuentra las pausas de la grabación, las muestra en la forma de onda y permite acortarlas, alargarlas o saltarlas. Archivos: **MP3, WAV, OGG, FLAC, M4A/AAC, WMA**. Solo audio: los archivos de vídeo no son compatibles.

## Instalación y primer inicio
1. Ejecuta el instalador `TeacherPlay-<versión>-setup.exe` y elige el idioma.
2. Instala solo para ti (sin permisos de administrador) o para todos los usuarios del equipo (requiere administrador).
3. Abre el programa con el acceso directo TeacherPlay del escritorio o del menú Inicio.

El programa usa el idioma elegido en el instalador. Puedes cambiarlo en **Ajustes → Aspecto → Idioma** (al instante, sin reiniciar). Al cerrar, el programa recuerda dónde estabas y la próxima vez abre la misma grabación, posición y vista.

## Uso diario
- **Añadir grabaciones:** **+ Añadir** (Ctrl+O) o arrastra los archivos a la ventana. El programa copia las grabaciones a su propia biblioteca, así que después puedes mover los originales.
- **Forma de onda:** el sonido y las pausas tienen colores distintos. Clic = ir a ese punto. Ctrl+rueda del ratón = acercar, rueda o arrastrar = desplazar. Clic derecho = menú.
- **Pausas:** debajo de la forma de onda se ve la duración de cada fragmento. Haz clic en la duración de una pausa, escribe la nueva (p. ej. `2,5` o `1:05`, máximo 10 min) y pulsa Intro. Una pausa más larga recibe silencio extra; una más corta se recorta. **×** salta la pausa al reproducir (otro clic la recupera). En el menú: **Cambiar duración…**, **Recuperar duración original**. El archivo original nunca se modifica.
- **Detección de pausas:** el control **Umbral de silencio** (más alto = más pausas) y **Silencio mín.** (el silencio más corto que cuenta como pausa).
- **Línea de detalle:** doble clic en un fragmento (o **Ver en la línea de detalle** en el menú) lo muestra a todo lo ancho. Clic = nuevo marcador con descripción (p. ej. «Ejercicio 2a»), arrastrar = mover, clic derecho = descripción, color, borrar. Los marcadores también aparecen como líneas finas en la forma de onda. **Cerrar** oculta la línea.
- **Velocidad:** de 0,25× a 2,0× en pasos de 0,25×, sin cambiar el tono.
- **División automática:** **Detectar partes** (Ctrl+D) abre la **Vista previa de partes**. Ajusta **Separación entre partes ≥** y **Parte mín.**, y luego **Aplicar** o **Cancelar**. Se crean marcadores «Parte 1, 2…»; tus propios marcadores se mantienen. Un solo Ctrl+Z deshace toda la división.
- **Listas:** cada lista guarda su propia copia de los cambios (pausas, marcadores, nombres). El primer cambio crea «Mi lista». **Guardar como…** crea una lista nueva con los archivos. Clic derecho en un archivo → **Enviar a la lista**. **Importar** / **Exportar** guarda la lista en un archivo `.tpplaylist`: **Solo cambios** o **Con grabaciones** (para llevarla a otro equipo).
- **Deshacer:** **Deshacer** / **Rehacer** (botones ↶ ↷, Ctrl+Z / Ctrl+Y). La ayuda del botón indica qué se va a deshacer.

## Diseños y temas
**Ajustes → Aspecto**:
- **Diseño de ventana:** **Clásico** (archivos y listas arriba), **Estudio** (panel lateral con pestañas, forma de onda alta; para pantallas anchas), **Clase** (forma de onda y botones grandes, listas bajo «☰», sin herramientas de edición; ideal con un mando). Cambiar de diseño no cambia la grabación ni la posición.
- **Modo:** **Claro**, **Oscuro**, **Sistema**. **Tema:** **Rubí**, **Zafiro**, **Esmeralda**, **Amatista**, **Citrino**, **Ónice**.

## Atajos de teclado y mando
| Acción | Teclado | Mando |
|---|---|---|
| Reproducir / Pausar | Espacio | B, `.`, F5, Mayús+F5 |
| Saltar pausa | Intro | AvPág (PageDown) |
| Fragmento anterior (fragmento con sonido anterior) | Retroceso | RePág (PageUp) |
| Saltar pista (siguiente fragmento con sonido) | Ctrl+Intro | |
| Atrás / adelante 5 · 10 · 30 s | ← → · Mayús+← → · Alt+← → | |
| Al inicio de la grabación | Inicio | |
| Grabación anterior / siguiente | Ctrl+← / Ctrl+→ | |
| Más lento / más rápido (0,25×) | [ / ] | |
| Deshacer / Rehacer | Ctrl+Z / Ctrl+Y | |
| Acercar / alejar la forma de onda | Ctrl+= / Ctrl+− | |
| Añadir archivos · Detectar partes | Ctrl+O · Ctrl+D | |

Un mando de presentaciones funciona sin configurar nada, porque envía teclas normales. Los atajos no funcionan mientras escribes en un campo de texto. En el diseño **Clase**, deshacer y **Detectar partes** están desactivados. Puedes cambiar las teclas del mando en **Ajustes → Controles → Teclas del mando** (**Añadir tecla**, **Restablecer**). Ahí también eliges si los **Saltos ±5/10/30 s según el tiempo** usan el tiempo **de reproducción (tras cambiar pausas)** o **de la grabación original**.

## Actualizaciones
Al iniciarse, el programa busca una versión nueva y la descarga en segundo plano. La versión nueva funciona desde el siguiente inicio, así que nunca interrumpe una clase. En la parte superior de la ventana aparece un aviso con el botón **Volver a la versión anterior** (también en **Ajustes → Actualizaciones**). Después de volver, las actualizaciones automáticas quedan desactivadas (versión «fijada») y en cada inicio aparece un pequeño aviso de la versión nueva con el botón **Instalar**. Puedes reactivarlas con **Instalar actualizaciones automáticamente**. Si una versión nueva no arranca, el programa vuelve solo a la anterior. Las actualizaciones solo funcionan si el programa se instaló con el instalador. Si TeacherPlay está instalado para todos los usuarios, solo un administrador puede activar o desactivar las actualizaciones automáticas.

## Desinstalación
Desinstala TeacherPlay en la configuración de Windows (Aplicaciones). Aparece una ventana con dos casillas, ambas marcadas:
- **Quitar los archivos de audio copiados al programa**
- **Quitar mis ajustes y listas de este equipo**

Ambas marcadas = el programa se elimina sin dejar rastro. Una casilla desmarcada conserva esos datos en el equipo: solo las grabaciones (con un archivo `README.txt`) o las listas y los ajustes. Tus archivos originales (de los que añadiste las grabaciones) no se tocan. La desinstalación silenciosa (`/SILENT`, `/VERYSILENT`) lo borra todo; `/KEEPAUDIO` conserva las grabaciones y `/KEEPCONFIG`, los ajustes y las listas.

## Datos y licencia
Todos los datos están en la carpeta `%APPDATA%\TeacherPlay` (biblioteca de grabaciones, listas, ajustes, copias de seguridad anteriores a las actualizaciones). Las actualizaciones y la reinstalación no los borran. TeacherPlay es software libre con licencia GPL-3.0-or-later. Los gráficos del programa tienen licencia CC BY-SA 4.0. Las licencias de las bibliotecas usadas están en el archivo `THIRD-PARTY-NOTICES.txt` de la carpeta del programa.
