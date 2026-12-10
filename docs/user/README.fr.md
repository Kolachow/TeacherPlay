# TeacherPlay – guide pour l'enseignant

[English](../../README.md) · [Polski](README.pl.md) · [Español](README.es.md) · [Italiano](README.it.md) · **Français** · [Deutsch](README.de.md)

TeacherPlay est un lecteur d'enregistrements pour les cours de langues étrangères (Windows 10 et 11, 64 bits). Il trouve les pauses dans l'enregistrement, les affiche sur la forme d'onde et permet de les raccourcir, de les allonger ou de les sauter. Fichiers : **MP3, WAV, OGG, FLAC, M4A/AAC, WMA**. Audio uniquement : les fichiers vidéo ne sont pas acceptés.

## Installation et premier démarrage
1. Lancez le programme d'installation `TeacherPlay-<version>-setup.exe` et choisissez la langue.
2. Installez pour vous seul (sans droits d'administrateur) ou pour tous les utilisateurs de l'ordinateur (droits d'administrateur nécessaires).
3. Ouvrez le programme avec le raccourci TeacherPlay sur le bureau ou dans le menu Démarrer.

Le programme utilise la langue choisie lors de l'installation. Vous pouvez la changer dans **Paramètres → Apparence → Langue** (immédiatement, sans redémarrer). À la fermeture, le programme retient où vous en étiez et rouvre la fois suivante le même enregistrement, la même position et le même affichage.

## Utilisation courante
- **Ajouter des enregistrements :** **+ Ajouter** (Ctrl+O) ou glissez les fichiers dans la fenêtre. Le programme copie les enregistrements dans sa propre bibliothèque : vous pouvez ensuite déplacer les originaux.
- **Forme d'onde :** le son et les pauses ont des couleurs différentes. Clic = aller à cet endroit. Ctrl+molette = zoom, molette ou glisser = défilement. Clic droit = menu.
- **Pauses :** la durée de chaque fragment est affichée sous la forme d'onde. Cliquez sur la durée d'une pause, tapez la nouvelle (par ex. `2,5` ou `1:05`, 10 min au maximum) et appuyez sur Entrée. Une pause plus longue reçoit du silence en plus, une pause plus courte est coupée. **×** saute la pause pendant la lecture (un second clic la rétablit). Dans le menu : **Changer la durée…**, **Rétablir la durée d'origine**. Le fichier d'origine n'est jamais modifié.
- **Détection des pauses :** le curseur **Seuil de silence** (plus haut = plus de pauses) et **Silence min.** (le silence le plus court qui compte comme pause).
- **Ligne de détail :** un double-clic sur un fragment (ou **Afficher dans la ligne de détail** dans le menu) l'affiche sur toute la largeur. Clic = nouveau repère avec description (par ex. « Exercice 2a »), glisser = déplacer, clic droit = description, couleur, suppression. Les repères apparaissent aussi sous forme de traits fins sur la forme d'onde. **Fermer** masque la ligne.
- **Vitesse :** de 0,25× à 2,0× par pas de 0,25×, sans changer la hauteur de la voix.
- **Découpage automatique :** **Trouver les parties** (Ctrl+D) ouvre l'**Aperçu des parties**. Réglez **Pause entre parties ≥** et **Partie min.**, puis **Appliquer** ou **Annuler**. Des repères « Partie 1, 2… » sont créés ; vos propres repères restent. Un seul Ctrl+Z annule tout le découpage.
- **Playlists :** chaque playlist garde sa propre copie des modifications (pauses, repères, noms). La première modification crée « Ma playlist ». **Enregistrer sous…** crée une nouvelle playlist à partir de la liste des fichiers. Clic droit sur un fichier → **Envoyer vers la playlist**. **Importer** / **Exporter** enregistre la playlist dans un fichier `.tpplaylist` : **Modifications seules** ou **Avec enregistrements** (pour la transférer sur un autre ordinateur).
- **Annuler :** **Annuler** / **Rétablir** (boutons ↶ ↷, Ctrl+Z / Ctrl+Y). L'infobulle du bouton indique ce qui sera annulé.

## Dispositions et thèmes
**Paramètres → Apparence** :
- **Disposition :** **Classique** (fichiers et playlists en haut), **Studio** (panneau latéral à onglets, grande forme d'onde ; pour écrans larges), **Cours** (grande forme d'onde et gros boutons, listes sous « ☰ », sans outils de modification ; idéal avec une télécommande). Changer de disposition ne change ni l'enregistrement ni la position.
- **Mode :** **Clair**, **Sombre**, **Système**. **Thème :** **Rubis**, **Saphir**, **Émeraude**, **Améthyste**, **Citrine**, **Onyx**.

## Raccourcis clavier et télécommande
| Action | Clavier | Télécommande |
|---|---|---|
| Lecture / Pause | Espace | B, `.`, F5, Maj+F5 |
| Sauter la pause | Entrée | Page suivante (PageDown) |
| Fragment précédent (fragment sonore précédent) | Retour arrière | Page précédente (PageUp) |
| Sauter la piste (fragment sonore suivant) | Ctrl+Entrée | |
| Reculer / avancer de 5 · 10 · 30 s | ← → · Maj+← → · Alt+← → | |
| Au début de l'enregistrement | Origine (Home) | |
| Enregistrement précédent / suivant | Ctrl+← / Ctrl+→ | |
| Plus lent / plus rapide (0,25×) | [ / ] | |
| Annuler / Rétablir | Ctrl+Z / Ctrl+Y | |
| Zoom avant / arrière sur la forme d'onde | Ctrl+= / Ctrl+− | |
| Ajouter des fichiers · Trouver les parties | Ctrl+O · Ctrl+D | |

Une télécommande de présentation fonctionne tout de suite, car elle envoie des touches ordinaires. Les raccourcis ne fonctionnent pas pendant la saisie dans un champ de texte. Dans la disposition **Cours**, l'annulation et **Trouver les parties** sont désactivées. Vous pouvez changer les touches dans **Paramètres → Commandes → Touches de télécommande** (**Nouvelle touche**, **Réinitialiser**). Vous y choisissez aussi si les **Sauts ±5/10/30 s comptés en temps** utilisent le temps **de lecture (après modif. des pauses)** ou **de l'enregistrement original**.

## Mises à jour
Au démarrage, le programme vérifie s'il existe une nouvelle version et la télécharge en arrière-plan. La nouvelle version fonctionne à partir du démarrage suivant : un cours n'est donc jamais interrompu. En haut de la fenêtre, un message propose **Revenir à la version précédente** (aussi dans **Paramètres → Mises à jour**). Après ce retour, les mises à jour automatiques sont désactivées (version « épinglée ») et un petit message sur la nouvelle version, avec le bouton **Installer**, s'affiche à chaque démarrage. Vous pouvez les réactiver avec **Installer les mises à jour automatiquement**. Si une nouvelle version ne démarre pas, le programme revient tout seul à la précédente. Les mises à jour ne fonctionnent que si le programme a été installé avec le programme d'installation. Si TeacherPlay est installé pour tous les utilisateurs, seul un administrateur peut activer ou désactiver les mises à jour automatiques.

## Désinstallation
Désinstallez TeacherPlay dans les paramètres de Windows (Applications). Une fenêtre avec deux cases, toutes deux cochées, apparaît :
- **Supprimer les fichiers audio copiés dans le programme**
- **Supprimer mes paramètres et playlists de cet ordinateur**

Les deux cochées = le programme est supprimé sans laisser de trace. Une case décochée garde ces données sur l'ordinateur : seulement les enregistrements (avec un fichier `README.txt`) ou les playlists et les paramètres. Vos fichiers d'origine (ceux à partir desquels vous avez ajouté les enregistrements) ne sont pas touchés. La désinstallation silencieuse (`/SILENT`, `/VERYSILENT`) supprime tout ; `/KEEPAUDIO` garde les enregistrements, `/KEEPCONFIG` les paramètres et les playlists.

## Données et licence
Toutes les données se trouvent dans le dossier `%APPDATA%\TeacherPlay` (bibliothèque d'enregistrements, playlists, paramètres, copies de sauvegarde d'avant les mises à jour). Les mises à jour et la réinstallation ne les effacent pas. TeacherPlay est un logiciel libre sous licence GPL-3.0-or-later. Les graphismes du programme sont sous licence CC BY-SA 4.0. Les licences des bibliothèques utilisées se trouvent dans le fichier `THIRD-PARTY-NOTICES.txt` du dossier du programme.
