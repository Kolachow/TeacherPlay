# TeacherPlay – textes de l'interface (français).
# Chaque clé doit exister dans les 6 fichiers (test dans tp-i18n).
# Glossaire : pause = pauza, partie = część, repère = znacznik,
#             vitesse = tempo, playlist = playlista, forme d'onde = widmo.

## Main window
app-empty-hint = Ouvrez un fichier audio ou faites-le glisser dans la fenêtre.
app-analyzing = Analyse de l'enregistrement : { $name }…
app-file-filter = Fichiers audio
app-default-playlist = Ma playlist

## Errors
err-video-not-supported = Seuls les fichiers audio sont acceptés.
err-unsupported-format = Format non pris en charge : { $ext }
err-open-file = Impossible d'ouvrir le fichier : { $error }
err-file-dialog = Impossible d'ouvrir la fenêtre des fichiers. Les détails sont dans le journal du programme.
err-see-log = les détails sont dans le journal du programme
err-data = Erreur dans les données du programme : { $error }
err-edit = Impossible d'enregistrer la modification : { $error }

## Waveform
wf-seconds = { $value } s
wf-hint-edit-length = Cliquez pour saisir une nouvelle durée de pause
wf-hint-original-length = Durée d'origine : { $value }
wf-hint-skip = Sauter cette pause à la lecture
wf-hint-unskip = Cette pause est sautée : cliquez pour la rétablir
wf-invalid-length = Saisissez la durée en secondes, ex. 2,5 (10 min max.)
wf-menu-skip = Sauter la pause
wf-menu-unskip = Rétablir la pause
wf-menu-edit-length = Changer la durée…
wf-menu-restore = Rétablir la durée d'origine

## Detail line and markers
detail-close = Fermer
detail-hint-marker = Glisser pour déplacer · clic pour y aller · clic droit : nom, couleur, suppression
detail-marker-default = Repère { $number }
detail-label-empty = Le nom du repère ne peut pas être vide
detail-menu-edit-label = Changer le nom…
detail-menu-color = Couleur :
detail-color-default = Couleur du thème
detail-color-pick = Utiliser cette couleur
detail-menu-seek = Aller au repère
detail-menu-delete = Supprimer le repère

## Control bar
act-open-file = Ouvrir un fichier…
act-play = Lecture
act-pause = Pause
act-to-start = Au début
act-prev-file = Enregistrement précédent
act-next-file = Enregistrement suivant
act-seek-back-30 = Reculer de 30 s
act-seek-back-10 = Reculer de 10 s
act-seek-back-5 = Reculer de 5 s
act-seek-fwd-5 = Avancer de 5 s
act-seek-fwd-10 = Avancer de 10 s
act-seek-fwd-30 = Avancer de 30 s
act-skip-pause = Sauter la pause
act-skip-track = Sauter la piste
act-prev-part = Fragment précédent
act-tempo-down = Plus lent (−0,25×)
act-tempo-up = Plus rapide (+0,25×)
act-undo = Annuler
act-redo = Rétablir
act-zoom-in = Zoom avant
act-zoom-out = Zoom arrière
act-detect-parts = Trouver les parties
tip-remote = télécommande : { $keys }
tip-history = { $action } : { $what }
key-space = Espace
ctl-tempo = Vitesse
ctl-tempo-tip = Vitesse de 0,25× à 2,0× (la hauteur du son ne change pas)
ctl-silence-threshold = Seuil de silence
ctl-silence-threshold-tip = Niveau sous les passages forts à partir duquel le son compte comme silence. Plus haut = plus de pauses.
ctl-silence-min = Silence min.
ctl-silence-min-tip = Le plus court silence qui compte comme pause

## Placeholders

## Undo/redo descriptions
history-pause-length = durée de pause modifiée
history-pause-skip = pause sautée
history-pause-restore = pause rétablie
history-marker-add = repère ajouté
history-marker-edit = repère modifié
history-marker-remove = repère supprimé
history-auto-split = découpage en parties
history-item-add = fichier ajouté à la playlist
history-item-remove = fichier retiré de la playlist
history-item-move = fichier déplacé
history-item-rename = fichier renommé
history-send-to-playlist = envoi vers la playlist
history-playlist-rename = playlist renommée
history-batch = modifications groupées

## Panels
pnl-files-title = Fichiers chargés
pnl-add = + Ajouter
pnl-add-tip = Ajouter des fichiers audio (Ctrl+O)
pnl-add-title = Ajouter des fichiers audio
pnl-files-empty = Aucun fichier. Cliquez sur « + Ajouter » ou faites glisser des fichiers audio dans la fenêtre.
pnl-playlists-title = Playlists
pnl-playlists-empty = Aucune playlist. Modifiez une pause ou utilisez « Enregistrer sous… ».
pnl-save-as = Enregistrer sous…
pnl-save-as-tip = Créer une playlist avec les fichiers de la liste (et leurs modifications)
pnl-import = Importer
pnl-import-tip = Importer une playlist depuis un fichier .tpplaylist
pnl-import-title = Importer une playlist
pnl-export = Exporter
pnl-export-tip = Exporter la playlist ouverte vers un fichier .tpplaylist
pnl-export-title = Exporter la playlist
pnl-playlist-filter = Playlists TeacherPlay

## Context menu
pnl-menu-open = Ouvrir
pnl-menu-send = Envoyer vers la playlist
pnl-menu-new-playlist = Nouvelle playlist…
pnl-menu-rename = Renommer…
pnl-menu-up = Monter
pnl-menu-down = Descendre
pnl-menu-remove-list = Retirer de la liste
pnl-menu-remove-library = Retirer de la bibliothèque…
pnl-menu-export = Exporter…
pnl-menu-pl-delete = Supprimer…

## Dialogs
pnl-dlg-ok = OK
pnl-dlg-cancel = Annuler
pnl-dlg-saveas-title = Enregistrer comme nouvelle playlist
pnl-dlg-newpl-title = Nouvelle playlist
pnl-dlg-rename-pl-title = Renommer la playlist
pnl-dlg-rename-file-title = Renommer le fichier
pnl-dlg-rename-file-hint = Un nom vide rétablit le nom du fichier.
pnl-dlg-delete-title = Supprimer la playlist
pnl-dlg-delete-text = Supprimer la playlist « { $name } » ({ $count ->
         [one] { $count } fichier
        *[other] { $count } fichiers
    }) ? Ses modifications et l'historique d'annulation seront perdus. Action irréversible.
pnl-dlg-delete-confirm = Supprimer
pnl-dlg-remove-title = Retirer de la bibliothèque
pnl-dlg-remove-text = Retirer « { $name } » de la bibliothèque ? La copie enregistrée et son analyse seront effacées.
pnl-dlg-remove-history = L'historique d'annulation utilise cet enregistrement. Le retirer videra l'historique de toutes les playlists.
pnl-dlg-remove-confirm = Retirer
pnl-dlg-remove-in-line = L'enregistrement est utilisé { $lines ->
        [one] dans la ligne de détail
       *[other] dans les lignes de détail de { $lines } playlists
    }. Ces parties afficheront « enregistrement manquant » et ne seront pas lues.
pnl-dlg-remove-in-lists = L'enregistrement est utilisé { $lists ->
        [one] dans { $lists } liste d'extraits enregistrée
       *[other] dans { $lists } listes d'extraits enregistrées
    }. Ces parties afficheront « enregistrement manquant » et ne seront pas lues.
pnl-dlg-remove-in-line-lists = L'enregistrement est utilisé { $lines ->
        [one] dans la ligne de détail
       *[other] dans les lignes de détail de { $lines } playlists
    } et { $lists ->
        [one] dans { $lists } liste d'extraits enregistrée
       *[other] dans { $lists } listes d'extraits enregistrées
    }. Ces parties afficheront « enregistrement manquant » et ne seront pas lues.
pnl-dlg-remove-anyway = Retirer quand même
pnl-dlg-export-title = Exporter la playlist
pnl-dlg-export-text = Que doit contenir le fichier ?
pnl-dlg-export-mods = Modifications seules
pnl-dlg-export-full = Avec enregistrements

## Messages
pnl-sent = Envoyé vers la playlist « { $name } ».
pnl-exported = Playlist « { $name } » exportée ({ $count ->
         [one] { $count } fichier
        *[other] { $count } fichiers
    }).
pnl-exported-missing = Playlist « { $name } » exportée ({ $count ->
         [one] { $count } fichier
        *[other] { $count } fichiers
    }) ; manquants dans la bibliothèque et absents du fichier : { $missing ->
         [one] { $missing } enregistrement
        *[other] { $missing } enregistrements
    }.
pnl-imported = Playlist « { $name } » importée ({ $count ->
         [one] { $count } fichier
        *[other] { $count } fichiers
    }).
pnl-imported-missing = Playlist « { $name } » importée ({ $count ->
         [one] { $count } fichier
        *[other] { $count } fichiers
    }) ; manquants : { $missing ->
         [one] { $missing } enregistrement
        *[other] { $missing } enregistrements
    }, mais les modifications sont conservées.
pnl-err-in-use = L'enregistrement est utilisé dans les playlists : { $names }. Retirez-le d'abord.
pnl-err-in-use-short = L'enregistrement est utilisé dans une playlist.
pnl-err-name = Saisissez un nom de playlist (200 caractères max.).
pnl-err-too-new = Ce fichier de playlist vient d'une version plus récente de TeacherPlay.
pnl-err-playlist = Erreur de playlist : { $error }
pnl-err-export-too-large = La playlist n'a pas été exportée : le fichier serait trop volumineux pour être réimporté. Supprimez quelques extraits enregistrés ou éléments, puis réessayez.
pnl-err-import-too-large = La playlist n'a pas été importée : le fichier est trop volumineux ou contient trop d'éléments.
pnl-err-missing-file = Le fichier « { $name } » manque dans la bibliothèque.

## Auto split
split-part-label = Partie { $number }
split-title = Aperçu des parties
split-gap = Pause entre parties ≥
split-gap-tip = Une pause au moins aussi longue sépare les parties de l'exercice. Les pauses plus courtes (entre les phrases) restent dans la partie.
split-min-part = Partie min.
split-min-part-tip = Une partie plus courte (ex. le seul titre de l'exercice) est jointe à sa voisine.
split-summary = Parties : { $parts } (repères nouveaux : { $added }, déplacés : { $moved }, supprimés : { $removed })
split-user-markers = Vos repères ({ $count }) ne changent pas.
split-none = Aucune partie trouvée : pas de son au-dessus du seuil de silence.
split-up-to-date = Les repères des parties sont déjà à jour.
split-apply = Appliquer
split-apply-tip = Enregistre les repères « Partie 1…N » en une seule étape : un Ctrl+Z annule tout.
split-cancel = Annuler
split-applied = Découpage en parties ajouté : { $parts }.
split-stale = Les parties ont changé depuis l'aperçu (ex. seuil de silence) : vérifiez puis confirmez à nouveau.

## Settings and layouts
set-open = Paramètres
set-open-tip = Apparence (disposition, mode, thème), langue et mises à jour
set-title = Paramètres
set-appearance = Apparence
set-mode = Mode
set-theme = Thème
set-language = Langue
mode-light = Clair
mode-system = Système
mode-dark = Sombre
theme-ruby = Rubis
theme-sapphire = Saphir
theme-emerald = Émeraude
theme-amethyst = Améthyste
theme-citrine = Citrine
theme-onyx = Onyx
set-layout = Disposition
layout-classic = Classique
layout-classic-desc = Fichiers et playlists en haut ; dessous, la barre de commande, la forme d'onde et la ligne de détail.
layout-studio = Studio
layout-studio-desc = Fichiers et playlists dans un panneau latéral à onglets, grande forme d'onde, commandes en bas. Pour écrans larges.
layout-lesson = Cours
layout-lesson-desc = Pour faire cours : grande forme d'onde et gros boutons, listes cachées sous « ☰ », sans outils d'édition.
lesson-menu-tip = Afficher ou masquer fichiers et playlists
pnl-err-history-refs = Enregistrement non retiré : l'historique d'annulation l'utilise.

## Launcher (TeacherPlay.exe) – message box when the program cannot start
launcher-error-title = TeacherPlay
launcher-error-no-version = Impossible de démarrer TeacherPlay : aucune version installée du programme n'a été trouvée. Réinstallez TeacherPlay. Vos enregistrements, playlists et paramètres n'ont pas été modifiés.
launcher-error-start-failed = TeacherPlay (version { $version }) n'a pas pu démarrer ({ $detail }). Réessayez ou réinstallez TeacherPlay. Vos enregistrements, playlists et paramètres n'ont pas été modifiés.
launcher-error-other = TeacherPlay ne peut pas lire les informations d'installation. Réessayez ou réinstallez TeacherPlay. Vos enregistrements, playlists et paramètres n'ont pas été modifiés.

## Updates (banner, going back to the previous version, Settings → Updates)
upd-updated = TeacherPlay a été mis à jour vers la version { $version }.
upd-roll-back = Revenir à la version précédente
upd-roll-back-tip = Redémarre la version { $version }. Les mises à jour automatiques seront désactivées.
upd-dismiss = Masquer
upd-available = Une nouvelle version { $version } est disponible.
upd-available-failed = La version { $version } est disponible, mais elle n'a pas démarré correctement auparavant ; elle ne sera donc pas installée automatiquement.
upd-available-admin = Une nouvelle version { $version } est disponible. Un administrateur a désactivé les mises à jour automatiques sur cet ordinateur.
upd-install = Installer
upd-downloading = Téléchargement de la mise à jour { $version }…
upd-verifying = Vérification de la mise à jour { $version }…
upd-installing = Installation de la mise à jour { $version }…
upd-installed = La version { $version } est prête. Elle sera utilisée après le redémarrage du programme.
upd-restart = Redémarrer maintenant
upd-restart-manual = Fermez TeacherPlay et relancez-le pour terminer.
upd-fallback = La version { $from } n'a pas démarré correctement ; TeacherPlay est donc revenu à la version { $to }.
upd-fallback-restored = La version { $from } n'a pas démarré correctement ; TeacherPlay est donc revenu à la version { $to } et a restauré vos données d'avant la mise à jour. Les modifications faites dans la version { $from } ont été conservées dans la copie « { $folder } » (dossier snapshots dans les données du programme).
upd-restored = Vos données d'avant la mise à jour ont été restaurées. Les modifications faites dans la version plus récente ont été conservées dans la copie « { $folder } » (dossier snapshots dans les données du programme).
upd-err-integrity = La mise à jour a échoué : le fichier téléchargé est endommagé. Le programme réessaiera au prochain démarrage.
upd-err-signature = La mise à jour a été refusée : la signature numérique du fichier n'est pas valide.
upd-err-disk = La mise à jour a échoué : espace disque insuffisant ou pas d'autorisation d'écriture.
upd-err-snapshot = La mise à jour a été arrêtée : impossible d'enregistrer une copie de vos données. Vos données n'ont pas été modifiées.
upd-err-internal = La mise à jour a échoué à cause d'une erreur du programme.
upd-err-network = Impossible de télécharger la mise à jour. Vérifiez votre connexion Internet et réessayez.
upd-err-busy = Une mise à jour est déjà en cours dans une autre fenêtre de TeacherPlay.
upd-err-schema-too-new = Les données du programme viennent d'une version plus récente de TeacherPlay et il n'en existe pas de copie pour cette version. Installez la version plus récente. Vos données n'ont pas été modifiées.
upd-err-db-in-use = Impossible de restaurer vos données d'avant la mise à jour : une autre fenêtre de TeacherPlay les utilise. Fermez toutes les fenêtres du programme et relancez-le.
upd-err-state = Impossible de modifier les paramètres de mise à jour : { $error }
upd-err-changed = Les versions installées du programme ont changé entre-temps. Redémarrez le programme et réessayez.
upd-confirm-title = Revenir à la version précédente
upd-confirm-text = TeacherPlay va redémarrer dans la version { $version } et les mises à jour automatiques seront désactivées (vous pouvez les réactiver dans les Paramètres). Si la version plus récente a changé la façon d'enregistrer les données, vos données d'avant la mise à jour reviendront et les modifications faites depuis seront conservées dans une copie à part.
upd-confirm-ok = Revenir et redémarrer
upd-confirm-cancel = Annuler
set-updates = Mises à jour
set-version = Version du programme : { $version }
set-updates-unmanaged = Les mises à jour ne fonctionnent que si le programme a été installé avec le programme d'installation.
set-auto-update = Installer les mises à jour automatiquement
set-auto-update-tip = Désactivé : le programme reste à cette version (« épinglée ») et un petit message en haut de la fenêtre vous signale une nouvelle version.
set-auto-update-admin = Ce paramètre s'applique à tous les utilisateurs de cet ordinateur et seul un administrateur peut le modifier (lancez TeacherPlay en tant qu'administrateur).
set-roll-back = Revenir à la version { $version }…

# Phase 7: review 3 (P3-W4, P3-D3), controls in settings
err-files-skipped = Fichiers ignorés : { $count }. Ce ne sont pas des fichiers audio ou ils sont illisibles.
err-import-video = La playlist contient un fichier vidéo au lieu d'un enregistrement : elle n'a pas été importée.
err-import-not-audio = La playlist contient un enregistrement illisible : elle n'a pas été importée.
pnl-queued = Une autre tâche est en cours : les fichiers seront ajoutés ensuite.
set-controls = Commandes
set-jump = Sauts ±5/10/30 s comptés en temps
set-jump-schedule = de lecture (après modif. des pauses)
set-jump-original = de l'enregistrement original
set-remote = Touches de télécommande
set-remote-hint = Une télécommande de présentation envoie des touches ordinaires. Cliquez sur « Nouvelle touche » et appuyez sur le bouton de la télécommande.
set-remote-add = Nouvelle touche
set-remote-press = Appuyez sur une touche…
set-remote-clear = Effacer
set-remote-none = aucune
set-remote-conflict = La touche { $key } est déjà attribuée à : { $action }. L'attribuer ici ?
set-remote-assign = Attribuer
set-remote-cancel = Annuler
set-remote-reset = Réinitialiser

## On-demand update check (Settings → Updates)
upd-check-now = Rechercher les mises à jour
upd-check-checking = Recherche des mises à jour…
upd-check-up-to-date = Vous avez la dernière version ({ $version }).
upd-check-ready = La version { $version } est disponible. Elle a été téléchargée et sera utilisée après le redémarrage du programme.
upd-check-paused = La version { $version } est disponible. Les mises à jour automatiques sont désactivées : elle ne sera pas installée.
upd-check-offline = Pas de connexion à GitHub. Vérifiez votre connexion Internet et réessayez.
upd-check-error = Impossible de rechercher les mises à jour.

## About
about-title = À propos
about-name-version = { $name } { $version }
about-author = Auteur : { $author }
about-license = Licence : { $license }
about-license-text = Texte complet de la licence
about-notices = Licences des bibliothèques utilisées
about-repository = Code source sur GitHub

## Selection on the waveform, detail line with many parts, saved fragments (1.1)
wf-hint-select = Clic : sélectionner · Ctrl+clic : ajouter ou retirer · Maj+clic : sélectionner une plage · Double-clic : lire seulement cette partie
wf-menu-add-detail = Ajouter à la ligne de détail
wf-menu-play-selection = Lire la sélection
wf-menu-clear-selection = Effacer la sélection (Échap)
mk-hint-add = Double-cliquez pour ajouter un repère
detail-title-empty = Ligne de détail
detail-title-line = Ligne de détail · parties : { $parts } · enregistrements : { $recordings } · { $length }
detail-empty-line = Sélectionnez des parties sur la forme d'onde et faites-les glisser ici, ou choisissez « Ajouter à la ligne de détail » avec le clic droit.
detail-hint-line = Clic : placer le repère Début · Glisser : changer l'ordre · Clic droit : menu
detail-clear = Vider
detail-clear-tip = Retirer toutes les parties de la ligne de détail (Ctrl+Z les rétablit)
detail-close-tip = Replier la ligne de détail
detail-show = Afficher
detail-show-tip = Afficher la ligne de détail
detail-start = Début
detail-gap-invalid = Saisissez la pause en secondes, ex. 0,6
detail-menu-remove-part = Retirer de la ligne de détail (Suppr)
detail-menu-clear-start = Retirer le repère Début
detail-part-caption = { $name } · partie { $number } · { $length }
detail-part-caption-short = { $name } · { $length }
detail-part-missing = { $name } · enregistrement manquant, ignoré
detail-skipped = Parties sans enregistrement ignorées : { $count }
detail-part-unreadable = { $name } · impossible à ouvrir, ignoré
detail-skipped-unreadable = Parties illisibles ignorées : { $count }. Impossible d'ouvrir : { $names }.
pl-copy-missing-recordings = Playlist copiée ; { $count ->
         [one] { $count } partie attend
        *[other] { $count } parties attendent
    } des enregistrements absents de la bibliothèque.
pl-copy-files-not-added = Fichiers non ajoutés à la copie de la playlist, car ils ne sont plus dans la bibliothèque : { $count }.
detail-nothing-to-play = La ligne de détail n'a aucune partie à lire.
detail-no-parts-selected = Sélectionnez au moins une partie avec du son sur la forme d'onde.
dl-title = Extraits enregistrés
dl-save = Enregistrer
dl-save-tip = Enregistrer la ligne de détail actuelle comme nouvelle liste
dl-empty = Aucun extrait enregistré. Enregistrez la ligne de détail avec le bouton disquette.
dl-row-tip = { $name } – parties : { $count }. Double-cliquez pour la charger dans la ligne de détail.
dl-menu-load = Charger dans la ligne de détail
dl-menu-play = Lire
dl-menu-rename = Renommer (F2)
dl-menu-replace = Remplacer par la ligne de détail actuelle
dl-menu-remove = Supprimer la liste (Suppr)
dl-dlg-rename-title = Renommer la liste
dl-default-name = Extraits
act-clear-selection = Effacer la sélection
act-delete-selected = Supprimer la sélection
act-rename = Renommer
history-detail-add = parties ajoutées à la ligne de détail
history-detail-remove = partie retirée de la ligne de détail
history-detail-move = ordre de la ligne de détail modifié
history-detail-clear = ligne de détail vidée
history-detail-gap = pause entre parties modifiée
history-detail-start = repère Début modifié
history-detail-list-save = extraits enregistrés
history-detail-list-rename = liste d'extraits renommée
history-detail-list-remove = liste d'extraits supprimée
history-detail-list-replace = liste d'extraits remplacée
history-detail-list-move = liste d'extraits déplacée
history-detail-list-load = liste d'extraits chargée
history-part-note-set = description de partie ajoutée
history-part-note-edit = description de partie modifiée
history-part-note-remove = description de partie supprimée

# 1.1 – round 2 after testing (panels, Settings, gaps, part descriptions)
pnl-more = Autres commandes
pnl-dlg-saveas-hint = Saisissez un nom de playlist…
dl-open = Ouvrir
dl-open-tip = Charger la liste sélectionnée dans la ligne de détail (comme un double-clic)
detail-gap-tip = Pause après la partie : cliquez pour saisir la durée (Entrée enregistre, Échap annule) ; la molette de la souris ou les flèches ↑/↓ la modifient de 0,1 s (0–30 s)
wf-menu-describe = Décrire la partie… (F2)
wf-note-hint = Description de la partie (Entrée enregistre, Échap annule, vide la supprime)
set-remote-edit = Touches de télécommande…
