# TeacherPlay – textos de la interfaz (español).
# Cada clave debe existir en los 6 archivos (prueba en tp-i18n).
# Glosario: pausa = pauza, parte = część, marcador = znacznik,
#           velocidad = tempo, lista = playlista, forma de onda = widmo.

## Main window
app-empty-hint = Abre un archivo de audio o arrástralo a la ventana.
app-analyzing = Analizando grabación: { $name }…
app-file-filter = Archivos de audio
app-default-playlist = Mi lista

## Errors
err-video-not-supported = Solo se admiten archivos de audio.
err-unsupported-format = Formato no compatible: { $ext }
err-open-file = No se pudo abrir el archivo: { $error }
err-file-dialog = No se pudo abrir la ventana de archivos. Los detalles están en el registro del programa.
err-see-log = los detalles están en el registro del programa
err-data = Error en los datos del programa: { $error }
err-edit = No se pudo guardar el cambio: { $error }

## Waveform
wf-seconds = { $value } s
wf-hint-edit-length = Haz clic para escribir otra duración de pausa
wf-hint-original-length = Duración original: { $value }
wf-hint-skip = Saltar esta pausa al reproducir
wf-hint-unskip = Esta pausa se salta: haz clic para recuperarla
wf-invalid-length = Escribe la duración en segundos, p. ej. 2,5 (máx. 10 min)
wf-menu-skip = Saltar pausa
wf-menu-unskip = Recuperar pausa
wf-menu-edit-length = Cambiar duración…
wf-menu-restore = Recuperar duración original

## Detail line and markers
detail-close = Cerrar
detail-hint-marker = Arrastra para mover · clic para ir · botón derecho: nombre, color, borrar
detail-marker-default = Marcador { $number }
detail-label-empty = El nombre del marcador no puede estar vacío
detail-menu-edit-label = Cambiar nombre…
detail-menu-color = Color:
detail-color-default = Color del tema
detail-color-pick = Usar este color
detail-menu-seek = Ir al marcador
detail-menu-delete = Borrar marcador

## Control bar
act-open-file = Abrir archivo…
act-play = Reproducir
act-pause = Detener
act-to-start = Al inicio
act-prev-file = Grabación anterior
act-next-file = Grabación siguiente
act-seek-back-30 = Atrás 30 s
act-seek-back-10 = Atrás 10 s
act-seek-back-5 = Atrás 5 s
act-seek-fwd-5 = Adelante 5 s
act-seek-fwd-10 = Adelante 10 s
act-seek-fwd-30 = Adelante 30 s
act-skip-pause = Saltar pausa
act-skip-track = Saltar pista
act-prev-part = Fragmento anterior
act-tempo-down = Más lento (−0,25×)
act-tempo-up = Más rápido (+0,25×)
act-undo = Deshacer
act-redo = Rehacer
act-zoom-in = Acercar
act-zoom-out = Alejar
act-detect-parts = Detectar partes
tip-remote = mando: { $keys }
tip-history = { $action }: { $what }
key-space = Espacio
ctl-tempo = Velocidad
ctl-tempo-tip = Velocidad de 0,25× a 2,0× (el tono no cambia)
ctl-silence-threshold = Umbral de silencio
ctl-silence-threshold-tip = Nivel por debajo de las partes fuertes a partir del cual el sonido cuenta como silencio. Más alto = más pausas.
ctl-silence-min = Silencio mín.
ctl-silence-min-tip = El silencio más corto que cuenta como pausa

## Placeholders

## Undo/redo descriptions
history-pause-length = cambio de duración de pausa
history-pause-skip = pausa saltada
history-pause-restore = pausa recuperada
history-marker-add = marcador añadido
history-marker-edit = marcador cambiado
history-marker-remove = marcador borrado
history-auto-split = división en partes
history-item-add = archivo añadido a la lista
history-item-remove = archivo quitado de la lista
history-item-move = archivo movido
history-item-rename = archivo renombrado
history-send-to-playlist = envío a la lista
history-playlist-rename = lista renombrada
history-batch = cambios en bloque

## Panels
pnl-files-title = Archivos cargados
pnl-add = + Añadir
pnl-add-tip = Añadir archivos de audio (Ctrl+O)
pnl-add-title = Añadir archivos de audio
pnl-files-empty = No hay archivos. Haz clic en «+ Añadir» o arrastra archivos de audio a la ventana.
pnl-playlists-title = Listas
pnl-playlists-empty = No hay listas. Cambia una pausa o usa «Guardar como…».
pnl-save-as = Guardar como…
pnl-save-as-tip = Crear una lista nueva con los archivos (y sus cambios)
pnl-import = Importar
pnl-import-tip = Importar una lista desde un archivo .tpplaylist
pnl-import-title = Importar lista
pnl-export = Exportar
pnl-export-tip = Exportar la lista abierta a un archivo .tpplaylist
pnl-export-title = Exportar lista
pnl-playlist-filter = Listas de TeacherPlay

## Context menu
pnl-menu-open = Abrir
pnl-menu-send = Enviar a la lista
pnl-menu-new-playlist = Lista nueva…
pnl-menu-rename = Renombrar…
pnl-menu-up = Subir
pnl-menu-down = Bajar
pnl-menu-remove-list = Quitar de la lista
pnl-menu-remove-library = Quitar de la biblioteca…
pnl-menu-export = Exportar…
pnl-menu-pl-delete = Borrar…

## Dialogs
pnl-dlg-ok = Aceptar
pnl-dlg-cancel = Cancelar
pnl-dlg-saveas-title = Guardar como lista nueva
pnl-dlg-newpl-title = Lista nueva
pnl-dlg-rename-pl-title = Renombrar lista
pnl-dlg-rename-file-title = Renombrar archivo
pnl-dlg-rename-file-hint = Si lo dejas vacío, vuelve el nombre del archivo.
pnl-dlg-delete-title = Borrar lista
pnl-dlg-delete-text = ¿Borrar la lista «{ $name }» con { $count ->
         [one] { $count } archivo
        *[other] { $count } archivos
    }? Se perderán sus cambios y el historial de deshacer. No se puede deshacer.
pnl-dlg-delete-confirm = Borrar
pnl-dlg-remove-title = Quitar de la biblioteca
pnl-dlg-remove-text = ¿Quitar «{ $name }» de la biblioteca? Se borrarán la copia guardada de la grabación y su análisis.
pnl-dlg-remove-history = El historial de deshacer usa esta grabación. Al quitarla se vaciará el historial de todas las listas.
pnl-dlg-remove-confirm = Quitar
pnl-dlg-remove-in-line = La grabación se usa en { $lines ->
        [one] la línea de detalle
       *[other] las líneas de detalle de { $lines } listas
    }. Esas partes mostrarán «falta la grabación» y no se reproducirán.
pnl-dlg-remove-in-lists = La grabación se usa en { $lists ->
        [one] { $lists } lista de fragmentos guardada
       *[other] { $lists } listas de fragmentos guardadas
    }. Esas partes mostrarán «falta la grabación» y no se reproducirán.
pnl-dlg-remove-in-line-lists = La grabación se usa en { $lines ->
        [one] la línea de detalle
       *[other] las líneas de detalle de { $lines } listas
    } y en { $lists ->
        [one] { $lists } lista de fragmentos guardada
       *[other] { $lists } listas de fragmentos guardadas
    }. Esas partes mostrarán «falta la grabación» y no se reproducirán.
pnl-dlg-remove-anyway = Quitar de todos modos
pnl-dlg-export-title = Exportar lista
pnl-dlg-export-text = ¿Qué debe incluir el archivo?
pnl-dlg-export-mods = Solo cambios
pnl-dlg-export-full = Con grabaciones

## Messages
pnl-sent = Enviado a la lista «{ $name }».
pnl-exported = Lista «{ $name }» exportada ({ $count ->
         [one] { $count } archivo
        *[other] { $count } archivos
    }).
pnl-exported-missing = Lista «{ $name }» exportada ({ $count ->
         [one] { $count } archivo
        *[other] { $count } archivos
    }); faltaban { $missing ->
         [one] { $missing } grabación
        *[other] { $missing } grabaciones
    } en la biblioteca y no están en el archivo.
pnl-imported = Lista «{ $name }» importada ({ $count ->
         [one] { $count } archivo
        *[other] { $count } archivos
    }).
pnl-imported-missing = Lista «{ $name }» importada ({ $count ->
         [one] { $count } archivo
        *[other] { $count } archivos
    }); faltan { $missing ->
         [one] { $missing } grabación
        *[other] { $missing } grabaciones
    }, pero los cambios se han guardado.
pnl-err-in-use = La grabación está en las listas: { $names }. Quítala primero de ellas.
pnl-err-in-use-short = La grabación está en una lista.
pnl-err-name = Escribe un nombre de lista (máx. 200 caracteres).
pnl-err-too-new = Este archivo de lista viene de una versión más nueva de TeacherPlay.
pnl-err-playlist = Error de lista: { $error }
pnl-err-export-too-large = No se exportó la lista: el archivo sería demasiado grande para volver a importarlo. Borra algunos fragmentos guardados o elementos y vuelve a intentarlo.
pnl-err-import-too-large = No se importó la lista: el archivo es demasiado grande o tiene demasiados elementos.
pnl-err-missing-file = Falta el archivo «{ $name }» en la biblioteca.

## Auto split
split-part-label = Parte { $number }
split-title = Vista previa de partes
split-gap = Separación entre partes ≥
split-gap-tip = Una pausa al menos así de larga separa las partes del ejercicio. Las pausas más cortas (entre frases) quedan dentro de la parte.
split-min-part = Parte mín.
split-min-part-tip = Una parte más corta (p. ej. solo el título del ejercicio) se une a la vecina.
split-summary = Partes: { $parts } (marcadores nuevos: { $added }, movidos: { $moved }, borrados: { $removed })
split-user-markers = Tus marcadores ({ $count }) no cambian.
split-none = No se encontraron partes: no hay sonido por encima del umbral de silencio.
split-up-to-date = Los marcadores de partes ya están al día.
split-apply = Aplicar
split-apply-tip = Guarda los marcadores «Parte 1…N» en un solo paso: un Ctrl+Z lo deshace todo.
split-cancel = Cancelar
split-applied = División en partes añadida: { $parts }.
split-stale = Las partes cambiaron desde la vista previa (p. ej. el umbral de silencio): revísala y confirma otra vez.

## Settings and layouts
set-open = Ajustes
set-open-tip = Aspecto (diseño de ventana, modo, tema), idioma y actualizaciones
set-title = Ajustes
set-appearance = Aspecto
set-mode = Modo
set-theme = Tema
set-language = Idioma
mode-light = Claro
mode-system = Sistema
mode-dark = Oscuro
theme-ruby = Rubí
theme-sapphire = Zafiro
theme-emerald = Esmeralda
theme-amethyst = Amatista
theme-citrine = Citrino
theme-onyx = Ónice
set-layout = Diseño de ventana
layout-classic = Clásico
layout-classic-desc = Archivos y listas arriba; debajo, la barra de control, la forma de onda y la línea de detalle.
layout-studio = Estudio
layout-studio-desc = Archivos y listas en un panel lateral con pestañas, forma de onda alta y controles abajo. Para pantallas anchas.
layout-lesson = Clase
layout-lesson-desc = Para dar clase: forma de onda y botones grandes, listas ocultas bajo «☰», sin herramientas de edición.
lesson-menu-tip = Mostrar u ocultar archivos y listas
pnl-err-history-refs = No se quitó la grabación: el historial de deshacer la usa.

## Launcher (TeacherPlay.exe) – message box when the program cannot start
launcher-error-title = TeacherPlay
launcher-error-no-version = No se puede iniciar TeacherPlay: no se encontró ninguna versión instalada del programa. Vuelve a instalar TeacherPlay. Tus grabaciones, listas y ajustes no se han modificado.
launcher-error-start-failed = TeacherPlay (versión { $version }) no se pudo iniciar ({ $detail }). Inténtalo de nuevo o vuelve a instalar TeacherPlay. Tus grabaciones, listas y ajustes no se han modificado.
launcher-error-other = TeacherPlay no puede leer la información de la instalación. Inténtalo de nuevo o vuelve a instalar TeacherPlay. Tus grabaciones, listas y ajustes no se han modificado.

## Updates (banner, going back to the previous version, Settings → Updates)
upd-updated = TeacherPlay se ha actualizado a la versión { $version }.
upd-roll-back = Volver a la versión anterior
upd-roll-back-tip = Vuelve a iniciar la versión { $version }. Las actualizaciones automáticas se desactivarán.
upd-dismiss = Ocultar
upd-available = Hay una nueva versión { $version } disponible.
upd-available-failed = La versión { $version } está disponible, pero antes no se inició correctamente, así que no se instalará automáticamente.
upd-available-admin = Hay una nueva versión { $version } disponible. Un administrador ha desactivado las actualizaciones automáticas en este equipo.
upd-install = Instalar
upd-downloading = Descargando la actualización { $version }…
upd-verifying = Comprobando la actualización { $version }…
upd-installing = Instalando la actualización { $version }…
upd-installed = La versión { $version } está lista. Se usará cuando reinicies el programa.
upd-restart = Reiniciar ahora
upd-restart-manual = Cierra TeacherPlay y vuelve a abrirlo para terminar.
upd-fallback = La versión { $from } no se inició correctamente, así que TeacherPlay volvió a la versión { $to }.
upd-fallback-restored = La versión { $from } no se inició correctamente, así que TeacherPlay volvió a la versión { $to } y restauró tus datos de antes de la actualización. Los cambios hechos en la versión { $from } se guardaron en la copia «{ $folder }» (carpeta snapshots en los datos del programa).
upd-restored = Se han restaurado tus datos de antes de la actualización. Los cambios hechos en la versión más nueva se guardaron en la copia «{ $folder }» (carpeta snapshots en los datos del programa).
upd-err-integrity = La actualización falló: el archivo descargado está dañado. El programa lo intentará de nuevo la próxima vez que se inicie.
upd-err-signature = Se rechazó la actualización: la firma digital del archivo no es válida.
upd-err-disk = La actualización falló: no hay espacio suficiente en el disco o no hay permiso de escritura.
upd-err-snapshot = Se detuvo la actualización: no se pudo guardar una copia de tus datos. Tus datos no se han modificado.
upd-err-internal = La actualización falló por un error del programa.
upd-err-network = No se pudo descargar la actualización. Comprueba la conexión a internet e inténtalo de nuevo.
upd-err-busy = Ya hay una actualización en curso en otra ventana de TeacherPlay.
upd-err-schema-too-new = Los datos del programa vienen de una versión más nueva de TeacherPlay y no hay una copia para esta versión. Instala la versión más nueva. Tus datos no se han modificado.
upd-err-db-in-use = No se pueden restaurar tus datos de antes de la actualización porque otra ventana de TeacherPlay los está usando. Cierra todas las ventanas del programa y vuelve a abrirlo.
upd-err-state = No se pudieron cambiar los ajustes de actualización: { $error }
upd-err-changed = Las versiones instaladas del programa han cambiado mientras tanto. Reinicia el programa e inténtalo de nuevo.
upd-confirm-title = Volver a la versión anterior
upd-confirm-text = TeacherPlay se reiniciará en la versión { $version } y las actualizaciones automáticas se desactivarán (puedes activarlas en Ajustes). Si la versión más nueva cambió la forma de guardar los datos, volverán tus datos de antes de la actualización y los cambios hechos desde entonces se guardarán en una copia aparte.
upd-confirm-ok = Volver y reiniciar
upd-confirm-cancel = Cancelar
set-updates = Actualizaciones
set-version = Versión del programa: { $version }
set-updates-unmanaged = Las actualizaciones solo funcionan si el programa se instaló con el instalador.
set-auto-update = Instalar actualizaciones automáticamente
set-auto-update-tip = Desactivado: el programa se queda en esta versión («fijada») y un pequeño aviso en la parte superior de la ventana te informa de una nueva versión.
set-auto-update-admin = Este ajuste se aplica a todos los usuarios del equipo y solo un administrador puede cambiarlo (ejecuta TeacherPlay como administrador).
set-roll-back = Volver a la versión { $version }…

# Phase 7: review 3 (P3-W4, P3-D3), controls in settings
err-files-skipped = Archivos omitidos: { $count }. No son archivos de audio o no se pueden leer.
err-import-video = La lista contiene un archivo de vídeo en lugar de una grabación; no se ha importado.
err-import-not-audio = La lista contiene una grabación que no se puede leer; no se ha importado.
pnl-queued = Hay otra tarea en curso; los archivos se añadirán cuando termine.
set-controls = Controles
set-jump = Saltos ±5/10/30 s según el tiempo
set-jump-schedule = de reproducción (tras cambiar pausas)
set-jump-original = de la grabación original
set-remote = Teclas del mando
set-remote-hint = Un mando de presentación envía teclas normales. Haz clic en «Añadir tecla» y pulsa el botón del mando.
set-remote-add = Añadir tecla
set-remote-press = Pulsa una tecla…
set-remote-clear = Borrar
set-remote-none = ninguna
set-remote-conflict = La tecla { $key } ya está asignada a: { $action }. ¿Asignarla aquí?
set-remote-assign = Asignar
set-remote-cancel = Cancelar
set-remote-reset = Restablecer

## On-demand update check (Settings → Updates)
upd-check-now = Buscar actualizaciones
upd-check-checking = Buscando actualizaciones…
upd-check-up-to-date = Ya tienes la última versión ({ $version }).
upd-check-ready = La versión { $version } está disponible. Ya se ha descargado y se usará al reiniciar el programa.
upd-check-paused = La versión { $version } está disponible. Las actualizaciones automáticas están desactivadas, así que no se instalará.
upd-check-offline = No hay conexión con GitHub. Revisa tu conexión a internet e inténtalo de nuevo.
upd-check-error = No se pudieron buscar actualizaciones.

## About
about-title = Acerca de
about-name-version = { $name } { $version }
about-author = Autor: { $author }
about-license = Licencia: { $license }
about-license-text = Texto completo de la licencia
about-notices = Licencias de las bibliotecas usadas
about-repository = Código fuente en GitHub

## Selection on the waveform, detail line with many parts, saved fragments (1.1)
wf-hint-select = Clic: seleccionar · Ctrl+clic: añadir o quitar · Mayús+clic: seleccionar un rango · Doble clic: reproducir solo esta parte
wf-menu-add-detail = Añadir a la línea de detalle
wf-menu-play-selection = Reproducir selección
wf-menu-clear-selection = Quitar selección (Esc)
mk-hint-add = Doble clic para añadir un marcador
detail-title-empty = Línea de detalle
detail-title-line = Línea de detalle · partes: { $parts } · grabaciones: { $recordings } · { $length }
detail-empty-line = Selecciona partes en la forma de onda y arrástralas aquí, o elige «Añadir a la línea de detalle» con el botón derecho.
detail-hint-line = Clic: poner el marcador Inicio · Arrastrar: cambiar el orden · Botón derecho: menú
detail-clear = Vaciar
detail-clear-tip = Quitar todas las partes de la línea de detalle (Ctrl+Z las recupera)
detail-close-tip = Contraer la línea de detalle
detail-show = Mostrar
detail-show-tip = Mostrar la línea de detalle
detail-start = Inicio
detail-gap-invalid = Escribe la separación en segundos, p. ej. 0,6
detail-menu-remove-part = Quitar de la línea de detalle (Supr)
detail-menu-clear-start = Quitar el marcador Inicio
detail-part-caption = { $name } · parte { $number } · { $length }
detail-part-caption-short = { $name } · { $length }
detail-part-missing = { $name } · falta la grabación: se omite
detail-skipped = Partes sin grabación omitidas: { $count }
detail-part-unreadable = { $name } · no se puede abrir: se omite
detail-skipped-unreadable = Partes omitidas que no se pueden reproducir: { $count }. No se pudo abrir: { $names }.
pl-copy-missing-recordings = Copied the playlist; { $count ->
         [one] { $count } part is
        *[other] { $count } parts are
    } waiting for recordings that are not in the library.
pl-copy-files-not-added = Files not added to the playlist copy because they are no longer in the library: { $count }.
detail-nothing-to-play = La línea de detalle no tiene partes para reproducir.
detail-no-parts-selected = Selecciona en la forma de onda al menos una parte con sonido.
dl-title = Fragmentos guardados
dl-save = Guardar
dl-save-tip = Guardar la línea de detalle actual como una lista de fragmentos nueva
dl-empty = Aún no hay fragmentos guardados. Guarda la línea de detalle con el botón del disquete.
dl-row-tip = { $name } – partes: { $count }. Haz doble clic para cargarla en la línea de detalle.
dl-menu-load = Cargar en la línea de detalle
dl-menu-play = Reproducir
dl-menu-rename = Renombrar (F2)
dl-menu-replace = Reemplazar por la línea de detalle actual
dl-menu-remove = Borrar fragmentos (Supr)
dl-dlg-rename-title = Renombrar fragmentos
dl-default-name = Fragmentos
act-clear-selection = Quitar selección
act-delete-selected = Borrar lo seleccionado
act-rename = Renombrar
history-detail-add = partes añadidas a la línea de detalle
history-detail-remove = parte quitada de la línea de detalle
history-detail-move = cambio de orden en la línea de detalle
history-detail-clear = línea de detalle vaciada
history-detail-gap = cambio de separación entre partes
history-detail-start = cambio del marcador Inicio
history-detail-list-save = fragmentos guardados
history-detail-list-rename = fragmentos renombrados
history-detail-list-remove = fragmentos borrados
history-detail-list-replace = fragmentos reemplazados
history-detail-list-move = fragmentos movidos
history-detail-list-load = fragmentos cargados
history-part-note-set = descripción de parte añadida
history-part-note-edit = descripción de parte cambiada
history-part-note-remove = descripción de parte borrada

# 1.1 – round 2 after testing (panels, Settings, gaps, part descriptions)
pnl-more = Más opciones
pnl-dlg-saveas-hint = Escribe un nombre de lista…
dl-open = Abrir
dl-open-tip = Cargar la lista seleccionada en la línea de detalle (igual que doble clic)
detail-gap-tip = Separación tras la parte: haz clic para escribir la duración (Intro guarda, Esc cancela); la rueda del ratón o las flechas ↑/↓ la cambian en 0,1 s (0–30 s)
wf-menu-describe = Describir parte… (F2)
wf-note-hint = Descripción de la parte (Intro guarda, Esc cancela, vacía la borra)
set-remote-edit = Teclas del mando…
