; TeacherPlay installer custom messages – fr.
; Keys must be identical in all 6 files (pl, en, es, it, fr, de).
[CustomMessages]
AppComment=Lecteur d'enregistrements pour les cours de langues étrangères
StateWriteFailed=Impossible d'enregistrer le fichier %1 (code d'erreur %2). Le programme reconstruira son état au premier démarrage.
StateDirUnsafe=Le programme d'installation n'a pas pu préparer le dossier %1 en toute sécurité et a été arrêté. Fermez les programmes qui utilisent peut-être ce dossier et relancez l'installation.
FloorDowngrade=TeacherPlay est déjà installé sur cet ordinateur et nécessite la version %1 ou plus récente. Ce programme d'installation contient la version plus ancienne %2. Pour installer une version plus ancienne, désinstallez d'abord le programme.
; Uninstall page (include\uninstall.iss).
UninFormTitle=Désinstallation de %1
UninFormIntro=Le programme va être supprimé de cet ordinateur. Choisissez si vous voulez aussi supprimer les enregistrements et les paramètres.
UninAudio=Supprimer les fichiers audio copiés dans le programme
UninAudioInfo=Bibliothèque d'enregistrements : %1 fichiers, %2 Mo.
UninAudioInfoAll=Bibliothèques d'enregistrements de tous les utilisateurs : %1 fichiers, %2 Mo.
UninConfig=Supprimer mes paramètres et playlists de cet ordinateur
UninConfigAll=Supprimer les paramètres et playlists de tous les utilisateurs
UninConfigInfo=Base de données du programme : playlists, paramètres et copies de sauvegarde.
UninKeepNote=Les éléments non cochés resteront dans le dossier %1.
UninSharedNote=TeacherPlay est aussi installé pour tous les utilisateurs de cet ordinateur et utilise les mêmes données ; ces cases sont donc décochées par défaut.
UninButton=&Désinstaller
UninAppRunning=TeacherPlay est ouvert. Fermez-le (aussi dans les autres comptes d'utilisateur) et cliquez sur « Recommencer ».%n%nSi vous cliquez sur « Ignorer », certains fichiers risquent de ne pas être supprimés.
UninDecimalSep=,
UninReadmeTitle=TeacherPlay – bibliothèque d'enregistrements
UninReadme1=Ce dossier contient les fichiers audio copiés dans TeacherPlay. Il a été conservé lors de la désinstallation du programme (%1), selon votre choix.
UninReadme2=Les noms des fichiers sont les sommes de contrôle SHA-256 de leur contenu, et l'extension indique le format (par ex. .mp3, .wav). Les fichiers peuvent être ouverts avec n'importe quel lecteur audio.
UninReadme3=Les noms d'origine des fichiers et les playlists étaient enregistrés dans les paramètres du programme, qui ont été supprimés.
UninReadme4=Quand vous n'aurez plus besoin de ces fichiers, vous pourrez supprimer tout le dossier TeacherPlay.
; Newer version check on GitHub (include\github-check.iss).
GHNewerFound=Une version plus récente de %1 est disponible : %2 (ce programme d'installation contient la version %3).
GHDownloading=Téléchargement du programme d'installation de la nouvelle version...
GHProgress=%1 Mo sur %2 Mo
GHVerifying=Vérification de la somme de contrôle et de la signature numérique...
GHStarting=Démarrage du programme d'installation de la version %1...
GHSkip=&Ignorer
GHSkipHint=Cliquez sur « Ignorer » pour installer plutôt la version %1 de ce programme d'installation.
