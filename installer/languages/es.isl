; TeacherPlay installer custom messages – es.
; Keys must be identical in all 6 files (pl, en, es, it, fr, de).
[CustomMessages]
AppComment=Reproductor de grabaciones para clases de idiomas
StateWriteFailed=No se pudo guardar el archivo %1 (código de error %2). El programa reconstruirá su estado al iniciarse por primera vez.
StateDirUnsafe=El instalador no pudo preparar de forma segura la carpeta %1 y se ha detenido. Cierra los programas que puedan estar usando esta carpeta y vuelve a ejecutar el instalador.
FloorDowngrade=TeacherPlay ya está instalado en este equipo y necesita la versión %1 o posterior. Este instalador contiene la versión anterior %2. Para instalar una versión anterior, desinstala primero el programa.
; Uninstall page (include\uninstall.iss).
UninFormTitle=Desinstalación de %1
UninFormIntro=El programa se quitará de este equipo. Elige si quieres quitar también las grabaciones y los ajustes.
UninAudio=Quitar los archivos de audio copiados al programa
UninAudioInfo=Biblioteca de grabaciones: %1 archivos, %2 MB.
UninAudioInfoAll=Bibliotecas de grabaciones de todos los usuarios: %1 archivos, %2 MB.
UninConfig=Quitar mis ajustes y listas de este equipo
UninConfigAll=Quitar los ajustes y listas de todos los usuarios
UninConfigInfo=Base de datos del programa: listas, ajustes y copias de seguridad.
UninKeepNote=Lo que no marques se quedará en la carpeta %1.
UninSharedNote=En este equipo TeacherPlay también está instalado para todos los usuarios y usa los mismos datos, por eso estas casillas están desmarcadas de forma predeterminada.
UninButton=&Desinstalar
UninAppRunning=TeacherPlay está abierto. Ciérralo (también en otras cuentas de usuario) y haz clic en «Reintentar».%n%nSi haces clic en «Omitir», es posible que algunos archivos no se quiten.
UninDecimalSep=,
UninReadmeTitle=TeacherPlay – biblioteca de grabaciones
UninReadme1=Esta carpeta contiene archivos de audio copiados a TeacherPlay. Se conservó al desinstalar el programa (%1), como elegiste.
UninReadme2=Los nombres de archivo son sumas de comprobación SHA-256 de su contenido, y la extensión indica el formato (p. ej., .mp3, .wav). Los archivos se pueden abrir en cualquier reproductor de audio.
UninReadme3=Los nombres originales de los archivos y las listas estaban guardados en los ajustes del programa, que se han eliminado.
UninReadme4=Cuando ya no necesites estos archivos, puedes eliminar toda la carpeta TeacherPlay.
; Newer version check on GitHub (include\github-check.iss).
GHNewerFound=Hay una versión más nueva de %1: %2 (este instalador contiene la versión %3).
GHDownloading=Descargando el instalador de la versión más nueva...
GHProgress=%1 MB de %2 MB
GHVerifying=Comprobando la suma de comprobación y la firma digital...
GHStarting=Iniciando el instalador de la versión %1...
GHSkip=&Omitir
GHSkipHint=Haz clic en «Omitir» para instalar en su lugar la versión %1 de este instalador.
