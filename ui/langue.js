'use strict';
// Français et anglais. Le français reste écrit à sa place : dans index.html, et dans le code, précédé de tr :
//   tr('Fermer')    tr`Copie de ${n} en cours…`
// L'anglais est ici, sous la même phrase ({0}, {1}… : ses valeurs, dans l'ordre). Sans traduction, le français s'affiche.
// Une phrase changée ou ajoutée : sa ligne ici doit suivre ; `node essais/textes.mjs` nomme celles qui manquent ou ne servent plus.

const EN = {
  __proto__: null,

  // ---------- mots comptés : un|plusieurs
  'photo|photos': 'photo|photos',
  'vidéo|vidéos': 'video|videos',
  'fichier|fichiers': 'file|files',
  'étoile|étoiles': 'star|stars',
  'note|notes': 'rating file|rating files',
  'nom|noms': 'name|names',
  'déjà importée|déjà importées': 'already imported|already imported',

  // ---------- partout
  'Annuler': where => (where === 'message' ? 'Undo' : 'Cancel'),
  'Fermer': 'Close',
  'Plus': 'More',
  'Favoris': 'Favorites',
  'Favori': 'Favorite',
  'Garder': 'Keep',
  'Rejeter': 'Reject',
  'Nouvelle collection': 'New collection',
  'Lecture du dossier…': 'Reading the folder…',
  'Choisir un dossier': 'Choose a folder',
  'Choisir le dossier de photos': 'Choose the photo folder',
  'Choisir un autre dossier': 'Choose another folder',
  'Réessayer': 'Try again',
  'Sans date': 'No date',
  '{0} sur {1}': '{0} of {1}',
  '{0} Go': '{0} GB',
  '{0} Mo': '{0} MB',
  ' ou ': ' or ',
  ' ; ': '; ',
  ' ; et {0} de plus': '; and {0} more',
  ' et {0} de plus': ' and {0} more',

  // ---------- barre du haut
  'Rechercher une collection': 'Search collections',
  'Titre, catégorie, date (« hand nov », « 13/11 ») ou dossier. Sur l’accueil, il suffit de taper ; Échap efface, Entrée ouvre la première.':
    'Title, category, date (“hand nov”, “nov 13”) or folder. On the home page, just start typing. Esc clears, Enter opens the first one.',
  'Rechercher un numéro': 'Search photo numbers',
  'Un ou plusieurs numéros de photo, séparés par des espaces : 9349 9351 (Ctrl+F). Échap efface.':
    'One or more photo numbers, separated by spaces: 9349 9351 (Ctrl+F). Esc clears.',
  'Importer des photos depuis une carte SD dans un nouveau dossier': 'Import photos from an SD card into a new folder',

  // ---------- accueil
  'Où sont vos photos ?': 'Where are your photos?',
  'Choisissez leur dossier, Passevue s’occupe des sous-dossiers.\nVos photos restent chez vous, intactes. Aucun compte à créer.':
    'Choose their folder, and Passevue takes care of the subfolders.\nYour photos stay with you, untouched. No account to create.',
  'Nouvelle collection depuis une carte SD': 'New collection from an SD card',
  'Dossier de photos introuvable': 'Photo folder not found',
  'Vos favoris, votre tri et vos titres sont en sécurité, mais {0} ne répond pas. Rebranchez le disque (ou réveillez le lecteur réseau), puis cliquez sur « Réessayer ».':
    'Your favorites, marks and titles are safe, but {0} is not responding. Reconnect the drive (or wake the network drive), then click “Try again”.',
  'Aucune photo dans ce dossier': 'No photos in this folder',
  '{0} : format inconnu de Passevue.': '{0}: format not supported by Passevue.',
  'Dossier actuel : {0}': 'Current folder: {0}',
  'Catégories': 'Categories',
  'Toutes': 'All',
  '{0} en ligne seulement (OneDrive) : chacune se télécharge quand elle s’affiche.': '{0} online only (OneDrive): each one downloads when it is shown.',
  'Hors des collections : {0}': 'Outside the collections: {0}',
  '{0} non lu{1} ({2})': '{0} not read ({2})',
  '{0} en ligne seulement': '{0} online only',
  '{0} gardée{1}': '{0} kept',
  'Aucune collection ne correspond à « {0} ».': 'No collection matches “{0}”.',

  // ---------- une collection, les favoris
  'Couverture : faire glisser la photo, ou utiliser les flèches, pour la recadrer': 'Cover: drag the photo, or use the arrow keys, to reposition it',
  'Faire glisser la photo pour la recadrer': 'Drag the photo to reposition it',
  'Renommer cette collection': 'Rename this collection',
  'Retour aux collections': 'Back to collections',
  'Vidéos': 'Videos',
  'Gardées': 'Kept',
  'Rejetées': 'Rejected',
  'À trier': 'To review',
  'Vos photos gardées apparaîtront ici. Ouvrez une photo ou survolez-la, puis appuyez sur P.': 'Your kept photos will appear here. Open a photo or hover over it, then press P.',
  'Les photos rejetées apparaîtront ici. Ouvrez une photo ou survolez-la, puis appuyez sur X. Le fichier n’est jamais supprimé.':
    'Rejected photos will appear here. Open a photo or hover over it, then press X. The file is never deleted.',
  'Tout est trié. Place aux plus belles.': 'All sorted. Time to enjoy the best ones.',
  'Vos favoris apparaîtront ici. Survolez une photo, puis cliquez sur le cœur ou appuyez sur F.': 'Your favorites will appear here. Hover over a photo, then click the heart or press F.',
  'Vos favoris apparaîtront ici. Dans une collection, survolez une photo, puis cliquez sur le cœur ou appuyez sur F.':
    'Your favorites will appear here. In a collection, hover over a photo, then click the heart or press F.',
  'Voir les collections': 'See the collections',
  'Aucune photo ne porte ces numéros ici.': 'No photos with these numbers here.',
  'Aucune photo ne passe ces filtres.': 'No photos match these filters.',
  '{0}, toutes collections confondues': '{0}, from all collections',
  'Étoiles et retouches': 'Stars and edits',
  'Étoiles': 'Stars',
  '{0} (touche {1}). Un second clic les enlève': '{0} (press {1}). Click again to remove',
  'Cette photo n’a pas de RAW : ses étoiles restent dans Passevue.': 'This photo has no RAW file: its stars stay in Passevue.',
  'Étoiles non enregistrées pour {0}. {1}': 'Stars not saved for {0}. {1}',
  'aucune étoile': 'no stars',
  'Trier par': 'Sort by',
  'Trier par : {0}': 'Sort by: {0}',
  'Collection': 'Collection',
  'Les plus récentes d’abord': 'Newest first',
  'Les plus anciennes d’abord': 'Oldest first',
  'Nombre d’étoiles': 'Star rating',
  'Lightroom est ouvert : actualisez-y le dossier avant de retoucher, sinon il remet les anciennes étoiles.':
    'Lightroom is open: refresh the folder there before editing, or it will restore the old stars.',
  'Comment faire': 'Show me how',
  'Voir ces étoiles dans Lightroom': 'See these stars in Lightroom',
  "Lightroom ne relit pas tout seul un dossier qu'il a déjà affiché :": 'Lightroom does not reload a folder by itself once it has shown it:',
  'Lightroom Classic est ouvert : il ne montre ces étoiles qu’après avoir relu les fichiers.':
    'Lightroom Classic is open: it only shows these stars after reading the files again.',
  // les noms des commandes sont ceux des fichiers de langue de Lightroom 10.1 et de Classic 16.1
  'Dans l’onglet « Local », ouvrez le panneau Photos, à gauche.': 'On the “Local” tab, open the Photos panel on the left.',
  'Faites un clic droit sur le dossier, puis « Actualiser le dossier ».': 'Right-click the folder, then “Refresh Folder”.',
  "À faire avant de retoucher : sinon, Lightroom remet les anciennes étoiles. S'il trie par notation, les photos y changent de place. Dans l'autre sens, rien à faire : les étoiles données dans Lightroom arrivent ici toutes seules.":
    'Do this before editing, or Lightroom will restore the old stars. If photos are sorted by rating there, they will move. The other way round, there is nothing to do: stars set in Lightroom appear here on their own.',
  'Dans le module Bibliothèque, sélectionnez les photos.': 'In the Library module, select the photos.',
  'Dans le menu Métadonnées, choisissez « Lire les métadonnées depuis les fichiers ».': 'Metadata menu, “Read Metadata from Files”.',
  "Cette lecture ne s'annule pas et reprend aussi les réglages du fichier : une retouche que Classic n'y a pas enregistrée peut être perdue.":
    'This can’t be undone, and it also loads the settings in the file: edits that Classic has not saved there may be lost.',
  'Compris': 'Got it',
  'd’étoiles': 'star',
  '{0} ou plus': '{0} or more',
  'Retouchées': 'Edited',
  'Photos retouchées dans Lightroom': 'Photos edited in Lightroom',
  'RAW exportés ou non': 'RAW files with or without an export',
  'Exportés': 'Exported',
  'RAW qui ont déjà un export': 'RAW files that already have an export',
  'Sans export': 'Not exported',
  'RAW qui n\'ont pas encore d\'export': 'RAW files that have no export yet',
  'Copier ces {0} photos…': 'Copy these {0} photos…',
  'Copier cette photo…': 'Copy this photo…',
  'Taille': 'Size',
  'Taille des miniatures': 'Thumbnail size',
  'Ouvrir dans le lecteur vidéo': 'Open in the video player',
  'Rafale de {0} photos': 'Burst of {0} photos',
  'Sélectionner {0}': 'Select {0}',
  'Favori (F)': 'Favorite (F)',
  'exporté': 'exported',
  'Ce RAW a déjà un export : R le montre dans la photo ouverte': 'This RAW already has an export: open the photo and press R to see it',
  'retouchée dans Lightroom': 'edited in Lightroom',
  '{0} · Aperçu illisible ({1})': '{0} · Can’t read the preview ({1})',

  // ce qu'un lecteur d'écran dit d'une photo
  'à trier': 'to review',
  'gardée': 'kept',
  'rejetée': 'rejected',
  'favori': 'favorite',

  // ---------- marques, annulation
  '{0} sélectionnée{1}': '{0} selected',
  '{0} sur {1} sélectionnée{2}': '{0} of {1} selected',
  '{0} sélectionnées': '{0} selected',
  'mise{0} en favori': 'added to favorites',
  'retirée{0} des favoris': 'removed from favorites',
  'remise{0} à trier': 'back to “To review”',
  'gardée{0}': 'kept',
  'rejetée{0}': 'rejected',
  '{0} gardée, {1} autre{2} photo{3} de la rafale rejetée{4}.': '{0} kept, {1} other photo{2} in the burst rejected.',
  '{0} photos ne sont plus à leur place (renommées, déplacées ou supprimées) : marque non enregistrée. L’affichage est à jour, la marque peut être refaite.':
    '{0} photos are no longer where they were (renamed, moved or deleted): marks not saved. The display is up to date; the photos can be marked again.',
  'Cette photo n’est plus à sa place (renommée, déplacée ou supprimée) : marque non enregistrée. L’affichage est à jour, la marque peut être refaite.':
    'This photo is no longer where it was (renamed, moved or deleted): mark not saved. The display is up to date; the photo can be marked again.',
  'Rien à annuler.': 'Nothing to undo.',
  'Rien à annuler sur cette page.': 'Nothing to undo on this page.',
  'Annulé : {0}.': 'Undone: {0}.',
  '{0} changée{1} depuis, ailleurs : laissée{2} telle{3} quelle{4}.': '{0} changed elsewhere since then: left as is.',
  'Le dossier de photos a changé : affichage mis à jour.': 'The photo folder has changed; the display is up to date.',
  'Dans Passevue : P garde, X rejette, F met en favori, U enlève la marque, 0 à 5 donne les étoiles.': 'In Passevue: P keeps, X rejects, F adds to favorites, U clears the mark, 0 to 5 sets the stars.',
  'Dernière photo : {0} gardée{1}, {2} à trier.': 'Last photo: {0} kept, {2} to review.',

  // ---------- barre de sélection
  'Rejeter (X) : une simple marque, le fichier n\'est pas supprimé': 'Reject (X): only a mark, the file is not deleted',
  'Garder (P)': 'Keep (P)',
  'Copier vers un dossier…': 'Copy to a folder…',
  'Ou Ctrl+C : les photos dans le presse-papiers, à coller ailleurs avec Ctrl+V': 'Or Ctrl+C: copies the photos to the clipboard, to paste elsewhere with Ctrl+V',
  'Désélectionner': 'Deselect',

  // ---------- photo ouverte
  'Photo ouverte': 'Open photo',
  'I : vitesse, ouverture, ISO, focale': 'I: shutter speed, aperture, ISO, focal length',
  'La même photo avant ou après retouche, au même zoom (R)': 'The same photo before or after editing, at the same zoom (R)',
  'Voir le RAW': 'Show RAW',
  'Voir l’export': 'Show export',
  'Ou clic droit sur la photo': 'Or right-click the photo',
  'Fermer (Échap)': 'Close (Esc)',
  'Photo précédente': 'Previous photo',
  'Photo précédente (←)': 'Previous photo (←)',
  'Photo suivante': 'Next photo',
  'Photo suivante (→)': 'Next photo (→)',
  'Une simple marque, le fichier n\'est pas supprimé. Maj+X : rejeter, puis photo suivante. U enlève la marque':
    'Only a mark, the file is not deleted. Shift+X: reject, then next photo. U clears the mark',
  'Maj+F : favori, puis photo suivante': 'Shift+F: favorite, then next photo',
  'Maj+P : garder, puis photo suivante. U enlève la marque': 'Shift+P: keep, then next photo. U clears the mark',
  'Gardée': 'Kept',
  'Rejetée': 'Rejected',
  'rafale, photo {0} sur {1}': 'burst, photo {0} of {1}',
  'aperçu illisible': 'can’t read the preview',
  'RAW, avant retouche': 'RAW, before editing',
  'Aperçu {0} × {1}, la photo fait {2}': 'Preview {0} × {1}, the photo is {2}',
  'Ouvrir cette collection': 'Open this collection',
  'Aucun réglage de prise de vue dans ce fichier': 'No camera settings in this file',
  'flèche droite': 'right arrow',
  'Gardez les bonnes photos, rejetez les autres, {0} pour la suivante. Aucun fichier n’est supprimé.': 'Keep the good photos, reject the others, {0} for the next one. No files are deleted.',
  'Et maintenant, {0} pour la suivante.': 'Now {0} for the next one.',
  'Gardée.{0} À la fin, le filtre « Gardées » réunit toutes les photos gardées.': 'Kept.{0} At the end, the “Kept” filter shows all the kept photos.',
  'Rejetée, mais toujours sur le disque.{0}': 'Rejected, but still on disk.{0}',
  'En favori.{0} La page « Favoris » les réunit.': 'Added to favorites.{0} The “Favorites” page shows them all.',

  // ---------- menus
  'Retirer des favoris': 'Remove from favorites',
  'Enlever la marque': 'Clear the mark',
  'Copier la photo': 'Copy photo',
  'Copier les photos': 'Copy photos',
  'Copier, pour coller ailleurs': 'Copy to paste elsewhere',
  'Copier les noms, pour Lightroom': 'Copy file names for Lightroom',
  'Sélectionner': 'Select',
  'Tout sélectionner': 'Select all',
  'Ouvrir seulement ces photos': 'Open only these photos',
  'Dès deux photos sélectionnées : les ouvrir, elles seules, pour les comparer': 'With two or more photos selected: open only those, to compare them',
  'Utiliser en couverture': 'Use as cover',
  'Montrer dans l’explorateur': 'Show in File Explorer',
  'Montrer le dossier dans l’explorateur': 'Show folder in File Explorer',
  'Modifier…': 'Edit…',
  'Modifier le titre, la catégorie…': 'Edit title, category…',
  'Planche-contact…': 'Contact sheet…',
  'Chercher des numéros de photo': 'Find photo numbers',
  '{0} les filtres {1}': '{0} the {1} filters',
  '{0} les réglages de prise de vue': '{0} the camera settings',
  'Montrer': 'Show',
  'Cacher': 'Hide',
  'd’export': 'export',
  'Rafale, photo {0} sur {1}': 'Burst, photo {0} of {1}',
  'Garder celle-ci, rejeter les autres': 'Keep this one, reject the others',
  'Rafale suivante': 'Next burst',
  'Photo entière': 'Fit to screen',
  'Agrandir': 'Zoom in',
  'Diaporama': 'Slideshow',
  'Cette collection n’existe plus : son dossier a été déplacé, renommé ou supprimé.': 'This collection no longer exists: its folder was moved, renamed or deleted.',
  'Couverture de « {0} » mise à jour': '{0}: cover updated',

  // ---------- modifier une collection
  'Modifier la collection': 'Edit collection',
  'Titre': 'Title',
  'Catégorie': 'Category',
  'Un champ vide reprend le nom du dossier. Rien n\'est renommé sur le disque.': 'An empty field goes back to the folder name. Nothing is renamed on disk.',
  'Enregistrer': 'Save',

  // ---------- copier
  'Quelle version copier ?': 'Copy which version?',
  'Pour envoyer : {0}': 'To send: {0}',
  'S’ouvre partout.': 'Opens anywhere.',
  '{0}, sans retouche{1}.': '{0}, unedited{1}.',
  'C’est l’image de l’appareil': 'This is the camera’s own image',
  'Pour {0}, c’est l’image de l’appareil': 'For {0}, this is the camera’s own image',
  ', en taille réduite': ', at a reduced size',
  ', en taille réduite pour {0}': ', at a reduced size for {0}',
  'Pour retoucher : RAW': 'To edit: RAW',
  'Le fichier d’origine et ses notes Lightroom. S’il n’en a pas : 1 étoile si la photo est gardée, 5 si elle est aussi en favori.':
    'The original file and its Lightroom ratings. If it has none: 1 star if the photo is kept, 5 if it is also a favorite.',
  'JPEG de l’appareil, sans retouche': 'Camera JPEG, unedited',
  '{0} ({1} sur {2})': '{0} ({1} of {2})',
  'Copie de {0} en cours…': 'Copying {0}…',
  'Copie en cours : {0} sur {1}': 'Copying: {0} of {1}',
  '{0} copiée{1} dans {2}': '{0} copied to {2}',
  '{0} déjà présente{1}': '{0} already there',
  '{0} pour Lightroom à côté': '{0} for Lightroom alongside',
  '{0} notes différentes déjà là, laissées telles quelles': '{0} different rating files already there, left as they are',
  'une note différente déjà là, laissée telle quelle': 'one different rating file already there, left as it is',
  '{0}, {1} en échec. {2}.': '{0}, {1} failed. {2}.',
  '{0} photos copiées. Ctrl+V les colle dans un dossier ou un message.': '{0} photos copied. Ctrl+V pastes them into a folder or a message.',
  'Photo copiée. Ctrl+V la colle dans un dossier ou un message.': 'Photo copied. Ctrl+V pastes it into a folder or a message.',
  'Fichier RAW : pour donner un JPEG, « Copier vers un dossier… ».': 'RAW file: to hand over a JPEG, use “Copy to a folder…”.',
  'Dont {0} RAW : pour donner un JPEG, « Copier vers un dossier… ».': '{0} of them RAW: to hand over JPEGs, use “Copy to a folder…”.',
  '{0} fichiers introuvables n’ont pas été copiés.': '{0} files were not found and not copied.',
  'Un fichier introuvable n’a pas été copié.': 'One file was not found and not copied.',
  '{0} copié{1}. Dans Lightroom, Bibliothèque : Ctrl+F, « Nom de fichier », « Contient », puis Ctrl+V.':
    '{0} copied. In Lightroom, Library: Ctrl+F, “Filename”, “Contains”, then Ctrl+V.',
  'Les noms n’ont pas pu être copiés. Réessayez dans un instant.': 'The names could not be copied. Try again in a moment.',

  // ---------- fermer pendant une copie ou un import
  'Un import est en cours': 'An import is in progress',
  'Une copie est en cours': 'A copy is in progress',
  '« Attendre la fin » : Passevue reste ouverte et {0} continue. « Arrêter et fermer » : les photos déjà {1} restent, les autres ne sont pas {2}. Aucune photo incomplète n’est laissée.':
    '“Wait until done”: Passevue stays open and {0} continues. “Stop and close”: photos already {1} stay, the others are not {2}. No incomplete photo is left behind.',
  'l’import': 'the import',
  'la copie': 'the copy',
  'importées': 'imported',
  'copiées': 'copied',
  'Arrêter et fermer': 'Stop and close',
  'Attendre la fin': 'Wait until done',
  'Arrêt de l’import…': 'Stopping the import…',
  'Arrêt de la copie…': 'Stopping the copy…',

  // ---------- planche-contact, miniatures
  'Aucune photo à mettre sur la planche-contact.': 'No photos to put on the contact sheet.',
  'Planche-contact : préparation des images, {0} sur {1}': 'Contact sheet: preparing images, {0} of {1}',
  'Préparation des miniatures : {0} sur {1}{2}. Tri déjà possible.': 'Preparing thumbnails: {0} of {1}{2}. Culling can start now.',
  ', encore {0}': ', {0} left',

  // ---------- réglages
  'Réglages': 'Settings',
  'Dossier de photos': 'Photo folder',
  'Aucun dossier choisi': 'No folder chosen',
  'Changer…': 'Change…',
  'Thème': 'Theme',
  'Automatique': 'Automatic',
  'Clair': 'Light',
  'Sombre': 'Dark',
  'Langue': 'Language',
  'Favoris et tri': 'Favorites and marks',
  'Une copie garde les marques, les titres et les couvertures. Pas les photos.': 'A backup keeps marks, titles and covers. Not the photos.',
  'Enregistrer une copie…': 'Save a backup…',
  'Reprendre une copie…': 'Restore a backup…',
  'Copie du tri de Passevue': 'Passevue backup',
  'Tri de Passevue': 'Passevue backup',
  'Copie enregistrée : {0}': 'Backup saved: {0}',
  'Reprendre cette copie ?': 'Restore this backup?',
  '{0} marquée{1}': '{0} marked',
  '« {0} » contient {1}. Elle remplace le tri actuel : {2}.': '“{0}” has {1}. It replaces the current marks: {2}.',
  'Votre tri actuel est d\'abord mis de côté dans le dossier des données (« copies »).': 'Your current marks are first set aside in the data folder (“copies”).',
  'Reprendre': where => (where === 'import' ? 'Resume' : 'Restore'),
  'Tri repris : {0}.': 'Marks restored: {0}.',
  'Miniatures': 'Thumbnails',
  '{0} sur le disque': '{0} on disk',
  'Aucune sur le disque': 'None on disk',
  '. Une fois vidées, elles se refont à l\'affichage et au prochain lancement.': '. Once cleared, they are rebuilt as photos are shown and at the next launch.',
  'Vider': 'Clear',
  'Dossier des données': 'Data folder',
  'Aide et touches': 'Help and shortcuts',

  // ---------- aide et touches
  'Cliquez sur une photo pour l\'ouvrir en grand.': 'Click a photo to view it large.',
  'la garde,': 'keeps it,',
  'la rejette,': 'rejects it,',
  'montre la suivante. Rejeter ne supprime aucun fichier.': 'shows the next one. Rejecting never deletes a file.',
  'Le filtre « Gardées » réunit ensuite les photos gardées, prêtes à copier.': 'The “Kept” filter then shows the kept photos, ready to copy.',
  'Photo précédente, suivante': 'Previous or next photo',
  'Favori, ou ne plus l\'être': 'Add to favorites, or remove',
  'Enlever « Gardée » ou « Rejetée »': 'Clear “Kept” or “Rejected”',
  'Le même geste, puis photo suivante': 'The same, then next photo',
  'Rafale : garder cette photo, rejeter celles qui ne sont pas triées, passer à la suite': 'Burst: keep this photo, reject those not reviewed yet, move on',
  'Rafale précédente, suivante': 'Previous or next burst',
  'Agrandir, ou photo entière (aussi : double-clic, molette)': 'Zoom in, or fit to screen (also: double-click, mouse wheel)',
  'L\'autre version : RAW ou export': 'The other version: RAW or export',
  'Réglages de prise de vue': 'Camera settings',
  'Copier la photo, à coller ailleurs': 'Copy the photo to paste elsewhere',
  'Grille': 'Grid',
  'Encadrer une photo': 'Move to a photo',
  'L\'ouvrir. Entrée, sans photo encadrée : la première à trier': 'Open it. Enter, with no photo highlighted: the first one to review',
  'Les mêmes gestes, sur la sélection, sinon la photo encadrée ou sous la souris': 'The same, on the selection, or else on the highlighted photo or the one under the mouse',
  '+ clic': '+ click',
  'Dans une sélection : toutes les photos jusqu\'à celle-ci': 'In a selection: all photos up to this one',
  'Copier les photos, à coller ailleurs': 'Copy the photos to paste elsewhere',
  'Planche-contact': 'Contact sheet',
  'Clic droit': 'Right-click',
  'Les gestes d\'une photo': 'All actions for a photo',
  'Partout': 'Everywhere',
  'Annuler la dernière marque ou les dernières étoiles': 'Undo the last mark or stars',
  'Étoiles, les mêmes que dans Lightroom.': 'Stars, the same as in Lightroom.',
  'les enlève': 'removes them',
  'Chercher : une collection, ou des numéros de photo': 'Search: a collection, or photo numbers',
  'Agrandir, réduire la page, taille normale': 'Zoom the page in, out, back to normal',
  'Relire le dossier de photos': 'Reload the photo folder',
  'Cette aide': 'This help',
  'Carte SD': 'SD card',
  'Cocher la photo choisie avec les flèches': 'Select the photo reached with the arrow keys',
  'Cocher toutes les nouvelles photos': 'Select all new photos',
  'Maj': 'Shift',
  'Échap': 'Esc',
  'Espace': 'Space',
  'Entrée': 'Enter',

  // ---------- importer
  'Où ranger vos photos ?': 'Where should your photos go?',
  'Choisissez ou créez le dossier qui réunira toutes vos collections. Chacune y aura son propre dossier.': 'Choose or create the folder that will hold all your collections. Each one gets its own folder there.',
  'Où sont les photos': 'Where the photos are',
  'Tout décocher': 'Deselect all',
  'Importer…': 'Import…',
  'Importer': 'Import',
  '{0} · Aperçu illisible': '{0} · Can’t read the preview',
  'La carte n’est plus branchée. Vos photos cochées le restent : remettez-la pour continuer.': 'The card is no longer connected. Your selected photos stay selected: put it back to continue.',
  'Autre dossier…': 'Other folder…',
  'Carte non détectée, téléphone, disque : choisir le dossier où sont les photos': 'Card not found, phone, drive: choose the folder where the photos are',
  'Choisir le dossier où sont les photos à importer': 'Choose the folder with the photos to import',
  'Lecture : {0} sur {1}…': 'Reading: {0} of {1}…',
  'Lecture…': 'Reading…',
  'Même nom et même poids dans {0}': 'Same name and size in {0}',
  'le dossier de photos': 'the photo folder',
  'déjà importée': 'already imported',
  'Choisissez vos photos sur la carte : elles sont copiées dans un dossier au nom de la collection. La carte n’est jamais modifiée.':
    'Choose your photos on the card: they are copied into a folder named after the collection. The card is never changed.',
  'Aucune photo lisible dans {0}.': 'No readable photos in {0}.',
  'Choisissez ci-dessus où sont les photos.': 'Choose above where the photos are.',
  'Branchez une carte, elle s’ouvrira ici d’elle-même. Pour un téléphone ou un disque : « Autre dossier… ».':
    'Connect a card and it will open here by itself. For a phone or a drive: “Other folder…”.',
  '{0} dans un format que Passevue ne lit pas encore.': '{0} in a format Passevue can’t read yet.',
  'Dossier illisible : {0}.': 'Can’t read folder: {0}.',
  'Tout est déjà importé': 'Everything is already imported',
  'Cocher': 'Select',
  'Décocher': 'Deselect',
  'ce jour': 'this day',
  'tout': 'all',
  '{0} cochée{1}, {2}': '{0} selected, {2}',
  '{0} encore cochée{1} : « Nouvelle collection » les retrouve.': '{0} still selected: find them again in “New collection”.',
  'Nom': 'Name',
  'Ranger dans': 'Save in',
  'Avancement': 'Progress',
  'Pas assez de place : il faut {0}, il reste {1}.': 'Not enough space: {0} needed, {1} left.',
  '« {0} » existe déjà : les photos s’y ajouteront, sans rien remplacer.': '“{0}” already exists: the photos will be added to it, nothing is replaced.',
  'Nouveau dossier : {0}': 'New folder: {0}',
  'Ajouter à cette collection': 'Add to this collection',
  'Importer {0}': 'Import {0}',
  'Import en cours': 'Importing',
  'Préparation…': 'Getting ready…',
  'Arrêter': 'Stop',
  'Arrêt…': 'Stopping…',
  '{0} sur {1}, {2} sur {3}': '{0} of {1}, {2} of {3}',
  'Import impossible': 'Can’t import',
  'Import arrêté': 'Import stopped',
  'Import incomplet': 'Import incomplete',
  'Import terminé': 'Import complete',
  '{0} copiée{1} dans « {2} »': '{0} copied to “{2}”',
  'Rien n’a été copié.': 'Nothing was copied.',
  'Rien n’a été copié, aucun dossier n’a été créé.': 'Nothing was copied, no folder was created.',
  '{0} restent à copier et sont encore cochées. Reprendre ne copie rien deux fois.': '{0} still to copy, and still selected. “Resume” never copies anything twice.',
  '1 photo reste à copier et est encore cochée. Reprendre ne copie rien deux fois.': '1 photo still to copy, and still selected. “Resume” never copies anything twice.',
  'En échec :': 'Failed:',
  'Une autre photo portait déjà ce nom, un numéro a été ajouté :': 'Another photo already had this name, so a number was added:',
  'Fichiers déjà là et différents, laissés comme ils sont :': 'Files already there and different, left as they are:',
  'L’accueil montre les dossiers qui contiennent des photos : celui-ci n’a que des vidéos et n’y paraît pas, mais elles sont bien copiées.':
    'The home page shows folders that contain photos: this one only has videos, so it does not appear there, but they have been copied.',
  'Ouvrir la collection': 'Open the collection',
  'Montrer le dossier': 'Show the folder',
};

// Les phrases que Rust renvoie, toujours en français (src/), avec leurs noms et leurs nombres. La première qui convient l'emporte.
// Les raisons données par Windows (« Accès refusé ») restent dans la langue de Windows.
const EN_RUST = {
  'Dossier de photos introuvable': 'Photo folder not found',
  'Dossier introuvable': 'Folder not found',
  'Un autre programme se sert du fichier .xmp. Réessayez dans un instant.': 'Another program is using the .xmp file. Try again in a moment.',
  'Le fichier .xmp à côté du RAW ne se lit pas : il est laissé tel quel.': 'The .xmp file next to the RAW can’t be read: it is left as is.',
  'Le RAW est introuvable. Vérifiez que le disque est branché.': 'The RAW was not found. Check that the drive is connected.',
  'Le dossier de photos, ou le fichier .xmp, est protégé en écriture.': 'The photo folder, or the .xmp file, is write-protected.',
  'Le disque est plein.': 'The disk is full.',
  'Cette collection n\'existe plus : son dossier a été déplacé, renommé ou supprimé.': 'This collection no longer exists: its folder was moved, renamed or deleted.',
  'Le changement n\'a pas été enregistré. Réessayez, ou vérifiez la place libre sur le disque. ({0})': 'The change was not saved. Try again, or check the free space on the disk. ({0})',
  'La copie n\'a pas été enregistrée. Choisissez un autre dossier. ({0})': 'The backup was not saved. Choose another folder. ({0})',
  'Ce fichier n\'est pas une copie du tri de Passevue, ou il est abîmé. Rien n\'a changé.': 'This file is not a Passevue backup, or it is damaged. Nothing has changed.',
  'La copie n\'a pas été reprise. Le tri n\'a pas changé. ({0})': 'The backup was not restored. The marks have not changed. ({0})',
  'Une copie est déjà en cours.': 'A copy is already in progress.',
  'Le dossier choisi pour la copie est introuvable : choisissez-en un autre.': 'The folder chosen for the copy was not found: choose another one.',
  'Ce dossier fait partie du dossier de photos : choisissez-en un en dehors.': 'This folder is inside the photo folder: choose one outside it.',
  'Cette vidéo a été déplacée ou supprimée.': 'This video was moved or deleted.',
  'Le presse-papiers est utilisé par un autre programme. Réessayez dans un instant. ({0})': 'The clipboard is in use by another program. Try again in a moment. ({0})',
  'Fichier introuvable, rien n\'a été copié. Vérifiez que le disque est branché.': 'File not found, nothing was copied. Check that the drive is connected.',
  'aucun JPEG de l\'appareil dans ce RAW': 'no camera JPEG in this RAW',
  'nom de fichier invalide': 'invalid file name',
  'ce n\'est plus la photo affichée, rouvrez la collection': 'no longer the photo shown; reopen the collection',
  'chemin refusé': 'path refused',
  'chemin refusé : {0}': 'path refused: {0}',
  'notes de {0} : {1}': 'ratings of {0}: {1}',
  '{0}. Vos photos et votre tri ne risquent rien, mais l\'affichage est plus lent.': '{0}. Your photos and marks are safe, but the display is slower.',
  'Le disque {0} est plein : les miniatures ne s\'enregistrent plus': 'Drive {0} is full: thumbnails are no longer saved',
  'Les miniatures ne s\'enregistrent pas dans {0}': 'Thumbnails can’t be saved in {0}',
  'Le fichier des favoris et du tri avait disparu. Passevue a repris la dernière copie : les marques posées depuis peuvent manquer.':
    'The file with favorites and marks had disappeared. Passevue restored the last backup: marks made since then may be missing.',
  'Le fichier des favoris et du tri était abîmé. Passevue a repris la dernière copie : les marques posées depuis peuvent manquer.':
    'The file with favorites and marks was damaged. Passevue restored the last backup: marks made since then may be missing.',
  'une autre fenêtre de Passevue enregistre depuis trop longtemps': 'another Passevue window has been saving for too long',
  'un autre fichier porte déjà ce nom': 'another file already has this name',
  'la copie diffère de l\'original': 'the copy differs from the original',
  'copie arrêtée': 'copy stopped',
  'La carte a été relue entre-temps : recommencez.': 'The card was read again in the meantime: start over.',
  'Cette carte n\'est plus branchée.': 'This card is no longer connected.',
  'Ce dossier contient trop de fichiers : choisissez un dossier plus précis.': 'This folder has too many files: choose a more specific one.',
  'Le nom doit commencer par une lettre ou un chiffre.': 'The name must start with a letter or a digit.',
  'Windows n\'accepte pas {0} dans un nom de dossier.': 'Windows does not allow {0} in a folder name.',
  'ce caractère invisible': 'this invisible character',
  '« {0} »': '“{0}”',
  '« {0} » est un nom réservé par Windows : choisissez-en un autre.': '“{0}” is a name reserved by Windows: choose another one.',
  'Le dossier où ranger la collection n\'existe plus.': 'The folder to put the collection in no longer exists.',
  'Un fichier s\'appelle déjà « {0} » à cet endroit.': 'A file named “{0}” already exists there.',
  '« {0} » n\'est pas lisible.': '“{0}” can’t be read.',
  '« {0} » est un lien vers un autre dossier : choisissez un autre nom.': '“{0}” is a link to another folder: choose another name.',
  'Ce nom est trop long pour Windows : raccourcissez-le.': 'This name is too long for Windows: make it shorter.',
  '« {0} » se mélangerait à d\'autres collections : choisissez un autre nom ou un autre endroit.': '“{0}” would get mixed up with other collections: choose another name or another place.',
  '« {0} » n\'existe plus.': '“{0}” no longer exists.',
  '« {0} » existe déjà.': '“{0}” already exists.',
  'La carte n\'est plus branchée : remettez-la, puis recommencez.': 'The card is no longer connected: put it back, then start over.',
  'Ce n\'est plus la carte qui a été lue, ou ses photos ont changé. Rien n\'a été copié : choisissez-la de nouveau en haut de la page.':
    'This is not the card that was read, or its photos have changed. Nothing was copied: choose it again at the top of the page.',
  'Pas assez de place : il faut {0}, il reste {1}. Rien n\'a été copié.': 'Not enough space: {0} needed, {1} left. Nothing was copied.',
  '{0} ({1}:)': '{0} ({1}:)', // une carte sans nom : « Carte (E:) »
  'Carte': 'Card',
  'Lecteur': 'Drive',
  '{0} Go': n => `${n.replace(',', '.')} GB`,
  '{0} Mo': '{0} MB',
  'Le dossier « {0} » n\'a pas pu être créé : {1}': 'The folder “{0}” could not be created: {1}',
  'La carte a été retirée': 'The card was removed',
  'Le disque est plein': 'The disk is full',
  'Le dossier de la collection n\'est plus joignable': 'The collection folder can no longer be reached',
  '{0} n\'est pas lisible : {1}': '{0} can’t be read: {1}',
  '{0} : {1}': '{0}: {1}', // une photo, et pourquoi elle n'a pas été copiée ; en dernier, car presque tout lui ressemble
};

// Au premier lancement, la langue de Windows. Le thème, écrit à chaque lancement, dit que Passevue a déjà servi : elle était alors en
// français, et le reste.
let lang = localStorage.lang ??= localStorage.theme !== undefined || /^fr\b/i.test(navigator.language) ? 'fr' : 'en';
// dates et nombres : « 13 November 2026 » pour un Britannique, « November 13, 2026 » pour un Américain
const LOCALE = { fr: 'fr-FR', en: /^en\b/i.test(navigator.language) ? navigator.language : 'en-US' };
const nb = (n, how) => n.toLocaleString(LOCALE[lang], how);

const filled = (en, values) => (typeof en === 'function' ? en(...values) : en.replace(/\{(\d)\}/g, (_, i) => values[i]));

/** tr('phrase') ou tr`phrase avec ${valeur}`. Une phrase qui a deux sens en anglais reçoit en plus où elle est : tr('Annuler', 'message'). */
function tr(text, ...values) {
  const parts = [].concat(text), en = lang === 'en' && EN[parts.reduce((key, part, i) => `${key}{${i - 1}}${part}`)];
  return en ? filled(en, values) : parts.reduce((fr, part, i) => fr + values[i - 1] + part);
}

/** Une phrase de Rust ; une valeur peut en être une aussi (la raison d'un échec). */
function fromRust(text) {
  if (lang === 'fr' || !text) return text;
  for (const [fr, en] of Object.entries(EN_RUST)) {
    const found = new RegExp(`^${fr.replace(/[.()]/g, '\\$&').replace(/\{\d\}/g, '([^]+)')}$`).exec(text);
    if (found) return filled(en, found.slice(1).map(fromRust));
  }
  return text;
}

// Ce que index.html écrit : relevé une fois en français, repeint à chaque changement de langue.
const written = [...document.querySelectorAll('body *')].flatMap(el => [
  ...['title', 'placeholder', 'aria-label'].filter(a => el.hasAttribute(a)).map(a => el.getAttributeNode(a)),
  ...[...el.childNodes].filter(n => n.nodeType === Node.TEXT_NODE && n.data.trim()),
]).map(node => [node, node.nodeValue]);

function setLang(l) {
  document.documentElement.lang = localStorage.lang = lang = l;
  for (const [node, fr] of written) node.nodeValue = fr.replace(/\S([^]*\S)?/, words => tr(words));
  for (const b of document.querySelectorAll('[data-lang]')) b.setAttribute('aria-pressed', b.dataset.lang === l);
}
setLang(lang);
