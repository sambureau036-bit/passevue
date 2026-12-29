# Passevue

Galerie photo locale : chaque dossier de photos devient une collection, avec sa carte, comme sur une planche-contact.
Aucune photo n'est jamais modifiée, déplacée, remplacée ni effacée. Passevue n'écrit dans le dossier de photos que pour y ajouter
les photos importées d'une carte (« Nouvelle collection », plus bas) et pour donner des étoiles, dans le `.xmp` à côté du RAW
(« Étoiles et Lightroom »). Aucun compte. Les photos ne quittent pas l'ordinateur. Passevue
utilise le composant WebView2 de Windows, que Microsoft met à jour par Internet.

## Installer

Télécharger le fichier : [dernière version](https://github.com/sambureau036-bit/passevue/releases/latest) (Windows 10 ou 11).

`Passevue_<version>_x64-setup.exe` installe Passevue pour le compte Windows courant, sans droits d'administrateur, avec une entrée dans
le menu Démarrer. Il télécharge le composant WebView2 de Microsoft s'il manque. Il parle français sur un Windows en français, anglais
ailleurs (`installateur/francais.nsh` et `anglais.nsh`).

- Nouvelle version : lancer le nouveau fichier. Il remplace le programme sans rien demander sur l'ancien ; favoris, tri et titres restent.
  Si Passevue est ouverte, il propose de la fermer. Une version plus ancienne que celle du PC est refusée.
- Passevue s'est appelée Planche jusqu'à la version 0.2.0. L'installateur retire l'ancien programme et ses raccourcis ; le tri est repris
  tel quel. Le programme reste `planche.exe` et ses données restent dans `fr.planche.galerie` : ces noms-là ne changent pas.
- Désinstaller : Paramètres > Applications. Favoris, tri et titres restent, sauf si l'on coche « Effacer aussi mes favoris, mon tri et mes
  titres (définitif) ». Les photos ne sont jamais touchées.
- L'installateur n'est pas signé : Windows avertit (« Informations complémentaires », puis « Exécuter quand même »), et le refuse quand
  le Contrôle intelligent des applications est activé. Message prêt à envoyer aux testeurs : `essais/message-testeurs.md`.

Si WebView2 manque ou date trop (avant la version 125) au lancement, Passevue le dit et propose la page de Microsoft.

## Utiliser

Au premier lancement, choisir le dossier de photos (celui d'une seule collection convient aussi), ou commencer par une carte SD.
Les miniatures se préparent en tâche de fond, avec le temps restant dans la barre du haut (sauf dans une fenêtre de moins de 940 points de large) ; on peut naviguer et trier tout de suite. La
page ouverte passe d'abord : la préparation s'arrête le temps de fabriquer les images qu'elle demande.

La fenêtre suit les codes de Lightroom : des barres et des panneaux gris autour des photos, sombres d'origine (« Réglages » : Sombre,
Crépuscule, Clair ou Automatique). À gauche, une bande d'outils (« Nouvelle collection », « Collections », « Filtres ») ouvre et ferme deux
panneaux : la liste des collections, par catégorie, et les filtres. Dans une fenêtre de moins de 1 000 points de large, un panneau se
pose par-dessus la page. La barre du bas porte les deux grilles (à proportions exactes, ou carrée avec le nom et le format autour de la
photo), « Trier par », le nombre de photos, les gestes sur la sélection et la taille des miniatures.

Photo ouverte, elle prend la place de la grille ; dessous, la pellicule (que son bouton cache), puis les mêmes boutons au même endroit :
`‹` les cinq étoiles, Favori, la rafale, Rejeter, Garder `›`, « Entière » ou « Agrandir » (photo agrandie, le niveau s'y lit : « 100 % »), et les informations. En haut à droite,
« Voir l'export » ou « Voir le RAW », « Plus » et « Fermer ». Tant qu'aucune photo n'a jamais été triée, une phrase sous la photo dit quoi faire ; elle s'en va après la première.

« Plus », au bout de chaque barre (collection, favoris, sélection, photo ouverte), réunit ce qui sert moins souvent, avec la touche de
chaque geste ; le clic droit sur la photo ouverte donne le même menu. `?` montre toutes les touches sur une seule feuille, sur toutes les
pages. Un filtre qui ne sert pas à la collection ou à l'onglet affichés reste à sa place, éteint. Une collection retrouve ses filtres et sa
place quand on y revient, jusqu'à la fermeture de Passevue.

| Dans une photo ouverte | Touche |
|---|---|
| Photo suivante / précédente | `→` `←` |
| Favori | `F` |
| Garder / Rejeter (la même touche l'enlève) / Enlever la marque | `P` `X` `U` |
| Étoiles (la même touche les enlève), aucune étoile | `1` à `5`, `0` |
| Marquer puis passer à la suivante | `Maj`+`P` `Maj`+`X` `Maj`+`U` `Maj`+`F` `Maj`+`0` à `5` |
| Zoom, photo entière | clic sur la photo, `Espace` ou `Z` (sous le pointeur) ; molette, glisser |
| Rafale suivante / précédente | `↓` `↑` |
| Garder cette photo, rejeter le reste de la rafale | `G` |
| Annuler le dernier geste (dans la grille aussi) | `Ctrl`+`Z` |
| Avant / après : le RAW d'un export, l'export d'un RAW | `R` |
| Informations (vitesse, ouverture, ISO, focale, objectif, date, dossier) | `I` |
| Diaporama (tout l'écran, photo suivante toutes les 4 s, en boucle) | `D` |
| Copier la photo, à coller ailleurs | `Ctrl`+`C` |
| Fermer | `Échap` |
| Toutes les touches | `?` |

`I` ouvre à droite le panneau des informations, lues dans le RAW (pour un export aussi : celui dont il vient), sinon dans le JPEG ; il
reste ouvert ou fermé d'une fois sur l'autre.

Diaporama : il passe la liste affichée (onglet, filtres ou favoris) sans barre ni flèches, le curseur disparaît après 2 s
d'immobilité, et chaque photo n'apparaît qu'une fois nette. `←` `→` avancent à la main ; `Échap`, `D`, un clic ou une autre
touche y mettent fin (la photo reste ouverte, et la touche fait son geste : `P` garde la photo affichée).

Le zoom et sa position restent d'une photo à l'autre (sauf entre une verticale et une horizontale) : on compare les photos
d'une rafale au même endroit. Quand l'image rangée dans le RAW est réduite, le nom est suivi de « Aperçu 1920 × 1440, la photo fait
5184 × 3888 » : à 100 %, la netteté ne se juge que sur cet aperçu. Avec le JPEG de l'appareil à côté, c'est lui qui s'affiche.

Dans l'onglet RAW, « exporté » marque un RAW qui a déjà un export, et les filtres « Exportés » et « Sans export »
servent quand il y a des deux. `R` garde le zoom : si l'export est recadré, les deux images ne se superposent pas.

Rafales, dans l'onglet RAW : au moins trois photos prises à une seconde d'écart au plus (heure lue dans le RAW). Dans la grille,
un trait sous chacune et leur nombre sur la première ; photo ouverte, « rafale, photo 3 sur 8 ». `G` garde la photo
affichée et rejette les autres photos de la rafale, sauf celles déjà triées, notées, retouchées ou en favori, puis passe à la rafale
suivante ; le message dit combien d'entre elles restent à trier. Il ne touche
que les photos affichées par les filtres en cours. La toute première fois, il dit ce qu'il va faire et attend un second appui. Dans « Gardées », pour une seconde passe, il rejette aussi les autres gardées.

`Ctrl`+`Z` annule le dernier geste en entier (une marque, un `G`, 500 photos rejetées d'un coup), puis celui d'avant, jusqu'à
l'ouverture de Passevue. Un geste sur plusieurs photos affiche aussi un message avec un bouton « Annuler », pendant 10 secondes ou
jusqu'au geste suivant. Une photo triée depuis dans une autre fenêtre de Passevue garde ce tri, et des étoiles changées depuis dans Lightroom restent. Il n'y a pas de « Rétablir », et les
titres, catégories et couvertures ne s'annulent pas. Dans un champ de texte, `Ctrl`+`Z` annule la frappe, comme partout.

`P`, `X`, `F` et `1` à `5` marchent dans les deux sens : un second appui sur la même touche enlève la marque. Sur une sélection, il ne
l'enlève que si toutes les photos l'ont déjà ; sinon il la donne à toutes. `Maj`+`P`, `X` ou `1` à `5`, qui passe à la photo suivante, n'enlève
jamais : repasser sur une photo déjà gardée la laisse gardée.

Un clic sur la photo agrandit l'endroit visé, un second revient à la photo entière. Agrandie, la glisser la déplace.

Tenir une touche fait défiler avec les flèches ; un geste (`P`, `G`, `F`…) ne se fait qu'une fois par appui.
`→` sur la dernière photo dit où en est le tri (« Dernière photo : 30 gardées, 12 à trier. »). `T` et `6` à `9`, qui marquent dans
d'autres logiciels, ne marquent rien : un message rappelle les touches de Passevue.

| Dans la grille | Touche |
|---|---|
| Choisir une photo (cadre) | `→` `←` `↓` `↑` |
| L'ouvrir | `Entrée` ou `Espace` |
| Aucune photo choisie : ouvrir la première à trier (dans « Gardées » ou « Rejetées » : la première) | `Entrée` |
| Au moins deux photos sélectionnées : ouvrir celles-ci seulement | `Entrée` |
| Favori, Garder, Rejeter, Enlever la marque | `F` `P` `X` `U` |
| Étoiles, les enlever | `1` à `5`, `0` |
| Étendre la sélection | `Maj`+flèches |
| Cocher la photo encadrée | `Ctrl`+`Espace` |

Les flèches partent de la photo encadrée, ou de celle sous la souris si elle vient de bouger. `Tab` entre dans la grille à la dernière photo
encadrée, et en sort au `Tab` suivant. Une photo qui quitte le filtre laisse le cadre à la suivante.

Départager quelques photos éloignées dans la grille : les sélectionner, puis `Entrée` (ou « Ouvrir seulement ces photos », dans le
« Plus » de la barre de sélection et au clic droit). La première s'ouvre, « 1 sur 3 sélectionnées » ; les flèches passent de l'une à
l'autre au même zoom, et `↑` `↓`, `G` et le diaporama s'en tiennent à elles. À la fermeture, la grille et la sélection sont comme
avant. `Espace` ouvre la photo encadrée parmi toutes les autres.

Partout : `Ctrl`+`+`, `Ctrl`+`−` et `Ctrl`+molette agrandissent ou réduisent toute la page, `Ctrl`+`0` revient à la taille normale. Cet
agrandissement n'est pas retenu à la fermeture. `F6` va de la barre du haut aux panneaux, à la page et à la barre du bas. `F5` relit le dossier de photos sans rien perdre de la page,
même photo ouverte ; si rien n'a changé, Passevue le dit.

Lecteurs d'écran : chaque photo de la grille dit son nom et son état (« A7V09349, gardée, favori ») ; photo ouverte, chaque
changement et chaque message sont annoncés. Vérifié par ce que Windows reçoit (UI Automation), **pas en écoutant** le Narrateur ou NVDA. Les
thèmes de contraste de Windows sont suivis ; vérifié par simulation.

Changer la taille des miniatures, la fenêtre, les panneaux ou un filtre laisse sous les yeux la photo du haut. La taille des miniatures est
retenue à part pour les RAW, pour les autres photos et pour l'accueil.
Une collection s'ouvre sur l'onglet choisi la dernière fois (« Photos » ou « RAW »), s'il a des photos.

« Nouvelle collection », sur l'accueil et en haut de la bande d'outils : importer des photos d'une carte SD. La carte branchée s'ouvre d'elle-même (lecteur
amovible, ou disque avec un dossier `DCIM`) ; « Autre dossier… » sert pour un disque. Les photos d'un téléphone sont à copier d'abord sur le PC :
Windows ne le présente pas comme un disque. Les photos sont rangées par jour ; on les coche
une par une (`Maj`+clic pour une plage, `Espace` au clavier), par jour, ou toutes (`Ctrl`+`A`). `Échap` revient à l'accueil sans perdre les coches.

- « Déjà importée » : même nom, même poids, même heure de prise de vue (sinon même début) et même fin de fichier quelque part dans le dossier
  de photos ; le milieu n'est pas comparé, et une copie qui n'est qu'en ligne est crue sans être lue. « Cocher tout » laisse ces photos de côté. « déjà importée, sans JPG » :
  son RAW y est, pas son JPEG ; importée dans la collection de son RAW, elle n'y apporte que ce qui manque.
- Ce que Passevue ne copie pas (HEIF, vidéo RAW, note vocale sans sa photo…) est compté en haut de la page et à la fin de l'import : « À copier
  vous-même avant d'effacer la carte : 3 HIF, 1 WAV. » À côté d'une photo de même nom, un tel fichier part avec elle. « Tout est déjà
  importé » ne paraît que s'il ne reste rien.
- Une carte n'est pas acceptée comme dossier de photos : ses photos y paraîtraient déjà importées. Un lecteur de cartes que Windows annonce
  comme un disque fixe n'est reconnu qu'à l'import, qui refuse alors d'y prendre des photos ; un dossier à part, créé sur cette carte pour les
  ranger, n'est pas reconnu.

- Les fichiers vont dans `<dossier de photos>\<nom>`, ou dans un dossier qui range déjà des collections, avec un sous-dossier vide
  `export <nom>`. Une photo emporte ses fichiers de même nom (RAW, JPEG, `.xmp`). Les noms et les dates ne changent pas.
- Rien n'est remplacé. Si une autre photo porte déjà le même nom, la nouvelle devient `nom (2)`, et c'est dit. Un `.xmp` déjà là et
  différent est laissé comme il est.
- Chaque copie est relue sur le disque et comparée à l'original avant de prendre son vrai nom. La carte n'est jamais modifiée.
- Arrêt, carte retirée, disque plein : ce qui est arrivé reste, le reste demeure coché ; recommencer ne copie rien deux fois. Une
  autre carte mise à la place de la première est refusée, même avec les mêmes noms de fichiers.
- Import coupé net (panne de courant, PC éteint) : Passevue le dit au lancement suivant, avec le nombre de photos qui manquent, et
  « Reprendre » les coche. `Échap` repose la question au lancement d'après, sauf si un autre import a eu lieu entre-temps. Pendant une copie, le PC ne se met pas en veille de lui-même ;
  fermer un portable l'y met toujours, et sur batterie un portable récent finit par s'endormir quand même.
- Un RAW dont l'aperçu ne se lit pas s'importe comme les autres.

Où en est le tri : chaque filtre porte le nombre de photos de l'onglet qu'il montre (« Gardées 30 », « À trier 492 »),
et la carte de l'accueil dit « 534 RAW · 33 photos · 12 gardées » (photos gardées dans les deux onglets).
Une fois le tri commencé, la liste des collections dit ce qu'il reste : « 47 à trier », puis « triée ».

Marques, en bas à gauche de la miniature : un drapeau plein pour une photo gardée, un drapeau barré et l'image grisée pour une rejetée, puis
les étoiles ; à droite, un cœur pour un favori. Photo ouverte, l'état s'écrit en haut (« Gardée », « Rejetée ») et se lit sur les
boutons, clairs quand ils sont en service.

Dans la grille : coche au survol ou `Ctrl`+clic pour sélectionner, `Maj`+clic pour une plage (plus près, elle raccourcit), `Ctrl`+`A` pour tout prendre.
Une photo triée que son filtre ne retient plus (gardée dans « À trier », rejetée dans « Gardées ») reste en place jusqu'au prochain affichage
de la grille ; `Ctrl`+`A`, « Copier ces N photos… » et la planche-contact ne la prennent plus.
Le cœur au survol met une photo en favori sans l'ouvrir. `F` `P` `X` `U` marquent aussi depuis la grille : la sélection
s'il y en a une, sinon la dernière photo désignée : sous la souris dès qu'elle bouge (ou sa molette), encadrée après `Échap`
depuis une photo ouverte ou un déplacement au clavier. La barre de sélection a les mêmes gestes (un second clic les défait).
Clic droit sur une miniature : favori, tri, sélection, couverture, explorateur, avec la touche de chaque geste (que l'on peut
aussi taper menu ouvert). Sur une photo sélectionnée, le menu vise toute la sélection. Clic droit sur une carte de l'accueil :
« Modifier… » et « Montrer le dossier dans l'explorateur ».

`Ctrl`+`C` (grille : comme `F` et `P` ; photo ouverte : elle-même) met les fichiers dans le
presse-papiers de Windows, comme l'explorateur : `Ctrl`+`V` les colle dans un dossier, un mail, une conversation. C'est le JPG
quand la photo en a un (export, sinon celui de l'appareil), sinon son fichier d'origine, et le message dit combien sont des RAW ;
pour choisir le format, « Copier vers un dossier… ».

« Copier vers un dossier… » (sélection, clic droit, ou « Plus » d'une photo ouverte) et « Copier ces N photos… » (filtre « Gardées », sans rien sélectionner) demandent la version.
Le dernier choix est proposé d'office : `Entrée` suffit.

- « Pour envoyer : JPEG » : l'export JPG de chaque photo, à défaut PNG ou WebP. Sans export, c'est l'image de l'appareil, sans
  retouche : le JPEG écrit à côté du RAW, ou celui rangé dedans (sans informations de prise de vue, avec la date du RAW).
- « Pour retoucher : RAW » : le fichier d'origine, avec son `.xmp` tel quel. Un RAW qui n'en a pas reçoit, à côté de sa copie, un
  `.xmp` avec 1 étoile s'il est gardé (lui ou, sans marque à lui, son export), 5 s'il est gardé et en favori ; rien s'il est rejeté ou à trier. Un `.xmp` différent déjà
  présent à l'arrivée n'est pas remplacé, et c'est dit. Rien n'est écrit dans le dossier photo.
- Les autres formats de la photo, quand elle en a.

Ces `.xmp` suivent la documentation d'Adobe et se relisent dans Passevue ; ils n'ont **pas été vérifiés dans Lightroom**. Importer
depuis ce dossier de copies, pas depuis une carte. Pour un `dng`, Lightroom peut préférer les notes rangées dans le fichier lui-même.

Pendant la copie, l'avancement s'affiche dans la barre du haut (au-dessus de celle du bas dans une fenêtre de moins de 1 140 points de large) ; en cas d'échec, le message reste (clic pour le fermer) et nomme les fichiers.
Une copie vers le dossier de photos ou l'un de ses sous-dossiers est refusée, même par un chemin réseau.
Un partage ouvert directement sur un sous-dossier du dossier de photos n'est pas reconnu.

Une photo n'est dite « déjà présente » qu'après comparaison de tout son contenu ; une autre photo du même nom devient `nom (2)`.
Chaque fichier est écrit sous un nom provisoire (`planche-….copie-en-cours`) et ne prend son vrai nom qu'une fois entier : une
copie coupée ne laisse pas de photo incomplète qui aurait l'air bonne, et la copie suivante vers ce dossier retire le reste.
Fermer la fenêtre pendant une copie demande : attendre la fin, ou arrêter et fermer.

Faire choisir quelqu'un loin de l'écran : « Planche-contact… » (dans « Plus », ou `Ctrl`+`P`) met les photos affichées (onglet et
filtres, ou la sélection) cinq par rangée, entières, avec leur numéro ; dans la boîte d'impression, « Enregistrer au format PDF ».
Au retour, taper ou coller les numéros choisis dans le champ du haut (« 9349 9351 », « n°9349, 51 et 53 », « 9349-9355 »,
« 9349 à 9355 », `A7V09349, A7V09351`, `#9349/9351` ou `A7V09349.ARW`) : la grille ne
garde que ces photos, prêtes pour `Ctrl`+`A` puis `F` ou `P`, même avec le curseur encore dans
le champ. `Entrée` garde les numéros et rend les touches au tri.
Un message entier peut se coller : ses dates, ses heures et ses numéros de téléphone ne comptent pas. Les numéros introuvables sont nommés
au-dessus des photos ; pour une photo cachée par un filtre ou rangée dans l'autre onglet, « Montrer » y mène.

Page Favoris : les collections de la plus récente à la plus ancienne, chacune avec sa ligne dans le panneau « Filtres ». Un RAW mis en favori pendant le tri se montre par son export dès qu'il en a un (`R` montre le RAW). Photo ouverte,
le nom de la collection y mène. Un favori retiré disparaît de la page quand la photo se ferme.

Retrouver une collection, sur l'accueil : taper directement, sans cliquer dans le champ. Chaque mot doit se trouver dans le
titre, la catégorie, la date (« hand nov », « 13/11/2026 », « 2025 ») ou le chemin du dossier ; les accents ne comptent pas,
« oe » trouve « œ » et les deux formes d'apostrophe se valent.
`Entrée` ouvre la première trouvée, `Échap` efface. Quand les collections couvrent plusieurs années, un intertitre les sépare.
`Ctrl`+`F` met le curseur dans le champ, sur toutes les pages. Photo ouverte aussi : taper un numéro la ferme et montre la grille ;
`Échap` ou `Entrée`, sans rien taper, ramène à la photo.

Retrouver une sélection dans Lightroom Classic : « Copier les noms », dans le « Plus » de la barre de sélection, met dans le presse-papiers
les noms des RAW (`A7V09349, A7V09351, …`). Dans Lightroom, Bibliothèque, choisir le dossier ou « Toutes les photos »,
puis `Ctrl`+`F`, « Nom de fichier », « Contient », et coller : seules ces photos restent affichées.

Couverture d'une collection : sans choix, c'est son premier export horizontal (un RAW seulement s'il n'y a
aucun export). « Utiliser en couverture », dans le « Plus » d'une photo ouverte ou au clic droit, en choisit une autre. Dans
« Modifier le titre, la catégorie… » (« Plus »), faire glisser la photo pour la recadrer (ou les flèches) : le cadrage est repris sur l'accueil.

## Langue

Français ou anglais, dans « Réglages », sans relancer. Au premier lancement, celle de Windows : le français s'il est en français, sinon
l'anglais ; qui se servait déjà de Passevue garde le français. Les touches, les dossiers (`export <nom>`) et le tri sont les mêmes dans les
deux langues. L'installateur est en français seulement. Les boîtes de fichiers et les messages d'erreur de Windows restent dans
la sienne.

## Ce qui compte comme une collection

- Un dossier qui contient des photos, avec ou sans RAW. RAW lus : Sony (`arw`), Canon (`cr2 cr3`), Nikon (`nef`), Fujifilm (`raf`),
  Olympus et OM System (`orf`), Panasonic (`rw2`), Pentax (`pef`), `dng` (drones, téléphones, Leica…). Passevue montre le JPEG
  que l'appareil a rangé dans le RAW ; il est plus petit que la photo chez Panasonic (1920 points), Olympus (3200), DJI (960),
  Google (2560) et Fujifilm (4416).
  Un RAW dont l'aperçu ne se lit pas montre son JPEG de même nom ; à défaut, sa miniature dit « Aperçu illisible ».
- Les formats que Passevue ne lit pas (`heic heif hif nrw srw`…) sont comptés sur la carte de la collection : « 2 fichiers non lus (HEIC) ».
- Les dossiers de rangement font partie de la collection du dessus : `raw`, `export`, `export <nom de la collection>`, `JPG`, `PNG`, `HD`,
  `Web`, `DCIM`, `Capture`, `Output`, un nom de format (`arw`, `cr3`…), les dossiers d'une carte mémoire (`100CANON`, `101MSDCF`).
- Un RAW et le JPEG que l'appareil a écrit au même instant ne font qu'une photo, dans l'onglet RAW, avec une seule marque : même
  dossier, même nom, même heure de prise de vue, écrits à une minute près, et aucune trace de retouche dans le JPEG. Dans le doute,
  ils restent deux photos. Un JPEG trié avant d'être réuni donne ses marques au RAW, et les
  reprend si ce RAW est supprimé ensuite. Ce JPEG ne compte pas comme un export.
- Un export (`jpg png tif webp`) est relié à son RAW quand son nom commence par celui du RAW ; les exports de même nom sont une
  seule photo en plusieurs formats, sauf s'ils viennent de deux dossiers de la carte.
- Un autre sous-dossier d'images revient à la collection du dessus si la moitié au moins de ses noms viennent des RAW de celle-ci ;
  sinon, c'est une collection à part. Un sous-dossier qui a ses propres RAW est toujours une collection à part.
- Les photos posées directement dans le dossier choisi forment une collection qui porte le nom de ce dossier. Quand le dossier choisi
  ne contient qu'une collection, elle s'ouvre aussitôt.
- Ne sont pas parcourus : les dossiers cachés, la corbeille, les aperçus de Lightroom (`.lrdata`) et, quand un disque entier est
  choisi, les dossiers de Windows et des programmes. Un disque entier est long à lire : la lecture ressert quelques minutes au plus.
- Catégorie = dossier parent. Un dossier de premier niveau qui contient d'autres collections (Spotting et Spotting\Le Mans)
  se range dans la catégorie de son propre nom. Si le dossier porte une date (`20261113`, `28_04_2026`, `2026-1-5`), elle sert de date à la collection,
  et le titre est le dossier parent (`Handball\20261113` : « Handball », avec « 13 novembre 2026 » en dessous ; les favoris et
  la photo ouverte gardent « Handball 13/11/2026 » pour distinguer deux matchs). Sous une année (`2026\2026-06-14`, `2025\12\24` de
  Lightroom), le titre est la date (« 14 juin 2026 ») et la catégorie l'année. Clic sur le titre, en haut d'une collection, pour la renommer ; « Plus » pour le titre et la catégorie.
- Les vidéos (`mp4 mov mts`) du dossier et de ses sous-dossiers sont listées dans un onglet « Vidéos » (nom, poids) ;
  un clic l'ouvre dans le lecteur de Windows. Passevue ne les lit pas et n'en fait pas de miniature. Une vidéo hors de toute
  collection n'apparaît pas.
- Dans une collection, les RAW sont rangés par heure de prise de vue (lue dans le fichier), puis par nom : le compteur de l'appareil
  repart à 0001 après 9999. Un export sans heure prend celle de son RAW ; une photo sans heure
  du tout, ou à l'heure vide (horloge jamais réglée), va à la fin.
- « Trier par », dans la barre du bas : les plus anciennes d'abord (d'office), les plus récentes d'abord, ou le nombre
  d'étoiles (à égalité, l'ordre de prise de vue). Le choix vaut pour toutes les collections. Une photo notée pendant que l'on trie
  par étoiles garde sa place jusqu'à la fermeture de la photo ouverte ou au prochain affichage de la grille. Les favoris ont leur
  propre choix, d'office par collection. L'accueil, lui, reste rangé de la collection la plus récente à la plus ancienne.

## Ouvrir une collection dans Lightroom

« Ouvrir dans Lightroom », en haut de chaque collection et dans son « Plus », ouvre son dossier dans Lightroom. Le bouton
n'apparaît que si Lightroom ou Lightroom Classic est installé. Si les deux le sont, c'est celui qui est ouvert ; sinon, Lightroom.

- Lightroom 10.1 (essayé le 25/12/2026) montre le dossier dans son onglet « Local », qu'il soit fermé ou déjà ouvert. Rien n'est
  importé ni envoyé en ligne.
- Lightroom n'ouvre qu'un dossier, sans ses sous-dossiers : celui qui contient le plus de RAW ou, sans RAW, le plus de photos. Passevue
  dit combien de photos sont dans d'autres dossiers.
- Déjà ouvert, Lightroom garde les anciennes étoiles d'un dossier qu'il a déjà affiché, même ouvert par ce bouton : si elles ont changé
  dans Passevue depuis, elle rappelle d'actualiser le dossier. Ce rappel revient à chaque clic sur le bouton, même après une relance de
  Passevue, tant que l'on n'a pas cliqué dessus. Fermé puis relancé par le bouton, Lightroom montre les nouvelles.
- Fermé au départ, Lightroom s'est ouvert une fois sur onze sans le dossier : cliquer de nouveau. Un clic pendant qu'il se ferme n'ouvre rien.
- Lightroom Classic reçoit le même dossier, mais ce qu'il en fait **n'a pas été essayé**.

## Ouvrir une collection dans LightCraft

« Ouvrir dans LightCraft », à côté du bouton de Lightroom et dans « Plus », montre la collection et ses étoiles dans LightCraft, le
logiciel libre d'ArtCraft. Le bouton n'apparaît que si LightCraft est installé. Il range ses photos dans une photothèque :
celles qu'il n'a pas encore y sont ajoutées là où elles sont, sans copie. Ce qui suit vaut pour LightCraft 0.24.

- LightCraft ne lit les étoiles d'un `.xmp` que la première fois qu'il voit la photo, même en parcourant son dossier dans « Local ».
  Passevue lui donne les nouvelles à chaque clic sur le bouton, et seulement à ce moment-là. Les retouches faites dans LightCraft ne
  changent pas.
- Des étoiles données dans LightCraft y restent, même si Passevue en a d'autres ; elle dit combien de photos sont dans ce cas.
- **LightCraft doit être fermé** : sa photothèque ne s'ouvre qu'une fois à la fois. Sinon, Passevue demande de le fermer et de recliquer.
- Une photo enlevée de LightCraft n'y revient pas.
- Une collection déplacée ou renommée depuis son ajout y est retrouvée à sa nouvelle place, retouches comprises. Si l'autre
  dossier existe toujours, LightCraft garde ses photos là-bas et n'ajoute pas les mêmes ici ; Passevue le dit.
- Il reçoit les RAW, et les photos qui n'en ont pas ; pas les exports des RAW.
- Sa grille ne montre d'origine les étoiles que sur la photo survolée ou sélectionnée : dans ses réglages, « Interface », « Grille », mettre « Notes
  et drapeaux » sur « Toujours ».
- Une photo sans RAW, un JPEG par exemple, y a aussi ses étoiles de Passevue : elles vont droit dans la photothèque, et le fichier ne
  change pas. Tant qu'elle n'en a pas dans Passevue, LightCraft montre celles inscrites dans le fichier, s'il y en a.
- Dans l'autre sens, une étoile donnée dans LightCraft n'arrive dans Passevue que s'il est réglé pour écrire les `.xmp` de lui-même.
- Réglé pour demander sa photothèque au démarrage, il peut en ouvrir une autre que celle qui a reçu les étoiles : la dernière ouverte.

## Étoiles et Lightroom

De 0 à 5 étoiles, comme dans Lightroom : touches `1` à `5`, `0` pour les enlever (avec `Maj` : puis photo suivante), ou un clic
sur les étoiles de la photo ouverte, de la barre de sélection ou du clic droit ; la même touche ou le même clic une seconde fois les enlève. `Ctrl`+`Z` annule.
Elles ne changent ni « Gardée », ni « Rejetée », ni « Favori », et l'inverse.

Elles sont dans le fichier `.xmp` de même nom, à côté du RAW, le même que celui de Lightroom : il n'y a rien à copier ni à exporter.
Passevue y change le nombre d'étoiles (`xmp:Rating`) et la date des notes (`xmp:MetadataDate`) ; tout le reste, réglages de
développement compris, reste à l'octet près, et le RAW n'est pas ouvert. Un RAW sans `.xmp` en reçoit un. Un `.xmp` protégé en
écriture, illisible, coupé, ou tenu plus d'une seconde par un autre programme n'est pas touché, et Passevue le dit. Une photo rejetée
dans Bridge (note -1) se montre sans étoile ; annuler les étoiles qu'on lui donne lui rend cette marque.

- Lightroom 10.1 (dossiers du PC, essayé le 22/12/2026) montre les étoiles de Passevue dès la première ouverture d'un dossier. Pour une
  photo qu'il a déjà affichée, il ne relit pas le `.xmp` tout seul, même en changeant de dossier : panneau Photos, clic droit sur le
  dossier, « Actualiser le dossier » (ou clic droit sur des photos, « Actualiser »). Trié par notation, il les change alors de place.
  **Sans cela, retoucher la photo dans Lightroom réécrit ses anciennes étoiles par-dessus celles de Passevue.**
  Après un redémarrage de Lightroom, il montre les nouvelles (essayé le 25/12/2026).
- Lightroom Classic **n'a pas été essayé**. D'après l'aide d'Adobe, il ne relit un `.xmp` que sur demande : module Bibliothèque,
  sélectionner les photos, menu Métadonnées, « Lire les métadonnées depuis les fichiers » (noms relevés dans les textes de Classic
  16.1). Cette lecture remplace **aussi les réglages de développement** du catalogue par ceux du fichier, sans annulation possible,
  dit Classic en anglais (sa version française dit par erreur le contraire) : une retouche jamais enregistrée en `.xmp` peut être perdue.
- Passevue propose la marche à suivre à la toute première photo notée (« Comment faire ») : celle du programme ouvert, ou les deux si elle ne sait pas
  lequel sert ; rien si aucun n'est installé. Ensuite, s'il est ouvert, elle le rappelle aux premières étoiles données depuis le dernier retour dans sa fenêtre,
  avec un bouton « Comment faire ».
- Dans l'autre sens, une étoile donnée dans Lightroom arrive dans Passevue dès que Lightroom a écrit son `.xmp`, en trois
  secondes environ si la fenêtre est visible, même photo ouverte, ou en y revenant. Classic ne l'écrit de lui-même que si l'option « Écrire
  automatiquement les modifications dans les fichiers sidecar (XMP/ACR) » est cochée.
- Un export a les étoiles de son RAW, et lui en donner en donne au RAW. Une photo sans RAW garde les siennes dans Passevue seulement :
  les écrire voudrait dire modifier l'image. Pour un `dng`, Lightroom range les siennes dans le fichier lui-même : elles ne suivent pas.

Passevue lit dans le même fichier :

- les étoiles, affichées en bas à gauche de la miniature et dans la barre de la photo ouverte ;
- le fait que la photo a des réglages de développement (`crs:HasSettings`), montré par le badge « ± ».

Un export reprend les notes du RAW dont il vient. Dans une collection, le groupe « Étoiles » du panneau « Filtres » trie
par nombre d'étoiles minimal et par photos retouchées ; il est éteint tant que l'onglet n'en contient pas.
Les drapeaux et les couleurs de Lightroom ne sont pas lus. 
Passevue peut rester ouverte pendant un export Lightroom : en revenant dans sa fenêtre, elle relit le dossier et, s'il a
changé (photos ajoutées, retirées, renommées ou ré-exportées), réaffiche la page en gardant l'onglet, les filtres et le défilement. Elle ne le fait
pas pendant qu'une photo est ouverte ou qu'une sélection est en cours : `F5` ou un changement de page suffit alors. Une marque posée sur
une photo qui n'est plus à sa place (renommée, déplacée, supprimée) est refusée avec un message, et la page se met à jour.

## Où sont les données

`%LOCALAPPDATA%\fr.planche.galerie\` : `state.json` (dossier choisi, favoris, tri, titres) et `cache\` (miniatures).
`window-state.json` retient l'écran, la taille et l'agrandissement de la fenêtre (elle s'ouvre agrandie au premier lancement,
ou si elle dépassait de l'écran) ; le supprimer est sans risque. Le module qui l'écrit crée aussi un dossier vide
`%APPDATA%\fr.planche.galerie\`. `import.json` n'existe que pendant un import ; resté là, il dit au lancement suivant ce qui manque.
Supprimer `cache\` est sans risque, il se reconstruit ; « Réglages » en donne le poids et le vide. Il se remplit de nouveau à l'affichage,
puis en entier au lancement suivant. À la fin de la préparation de fond, Passevue y retire les images
des photos ré-exportées, renommées ou supprimées ; changer de dossier de photos retire donc aussi celles de l'ancien. Favoris et tri sont rangés par chemin relatif, avec l'empreinte
du fichier (nom, poids, date) : un dossier renommé ou déplacé dans l'explorateur les retrouve à la relecture suivante, même
si un autre dossier a pris son ancien nom, et même si une carte y a été importée entre-temps. Des RAW renumérotés dans leur dossier (`Mariage-001`, `-002`…) gardent chacun
la leur. Un export refait garde sa marque, même si l'ancienne version est rangée ailleurs. Ils ne suivent pas une copie qui change la date des fichiers, ni un dossier dont une copie identique reste dans la
photothèque. Une photo importée ne reçoit pas les marques d'une ancienne du même nom. Limite : copiée par l'explorateur dans
le même dossier, une carte resservie avec les mêmes numéros montre les marques des anciennes photos, si elles ne sont plus nulle part.
Le titre, la catégorie et la couverture choisis dans Passevue suivent aussi le dossier renommé ou déplacé, reconnu à ses photos. Dans le
doute (deux copies du dossier, photos réparties ou versées dans un dossier plus grand), ils restent liés à l'ancien nom.

Changer de dossier de photos n'efface rien : le tri et les titres de l'ancien sont gardés à part, et reviennent avec lui ; une photo
copiée dans les deux dossiers reprend sa marque dans le nouveau, puis chaque dossier a la sienne. Choisir un
sous-dossier, le dossier du dessus, ou la même photothèque sur un disque qui a changé de lettre garde le tri.

Si le dossier de photos n'est pas joignable (disque débranché, lecteur réseau endormi), l'accueil le nomme et propose « Réessayer » :
rien n'est oublié. Une lecture du dossier qui dépasse 300 ms affiche « Lecture du dossier… » en bas à gauche.

Disque plein : si les miniatures ne peuvent plus être enregistrées, un message le dit une fois et la préparation s'arrête. Les photos
s'affichent quand même, plus lentement. La préparation reprend au lancement suivant.

Photos « en ligne seulement » (OneDrive, ou un service qui pose les mêmes attributs Windows : `OFFLINE`, `RECALL_ON_OPEN`,
`RECALL_ON_DATA_ACCESS`) : la carte de la collection en donne le nombre. Les ouvrir les télécharge : la préparation, l'accueil et la liste
d'une collection ne les ouvrent donc pas (sauf la couverture, quand toute la collection est en ligne), et chacune se télécharge quand sa
vignette s'affiche. D'ici là, elle est rangée en 3:2, par nom, sans ses notes Lightroom ; rouvrir la collection ensuite les donne.
Essayé avec l'attribut `OFFLINE` posé à la main, pas sur un vrai OneDrive.

Deux fenêtres de Passevue peuvent tourner en même temps : chacune repart du fichier avant d'écrire,
et `state.lock`, vide, les fait passer l'une après l'autre.
`state.bak.json` est la copie du dernier lancement, et `copies\` en garde une par jour d'utilisation, les dix dernières. Si
`state.json` est abîmé (il est alors rangé sous `state.bad.json`, sans remplacer un précédent) ou a disparu, Passevue repart d'elle-même de la dernière copie et
le dit. « Réglages », en haut à droite, enregistre une copie du tri où l'on veut (favoris, marques, titres, couvertures, pas les photos) et reprend
une copie, celles de `copies\` aussi. Avant une reprise, le tri actuel est rangé dans `copies\avant reprise <date>.json`, qui ne s'efface pas
tout seul. Un fichier qui n'est pas une copie du tri est refusé, et rien ne change. Une copie d'une autre version, plus ancienne ou plus
récente, convient. Le dossier de photos ouvert reste le même : une copie venue d'un autre PC y retrouve ses photos si elles y sont
rangées de la même façon ; s'il n'y en a pas d'ouvert, c'est celui de la copie. Pour repartir vraiment
de zéro : retirer aussi `state.bak.json` et `copies\`.
Les champs ajoutés à `state.json` par une version plus récente sont gardés. Le numéro de version est écrit dans « Réglages ».

## Modifier et recompiler

Rust + Tauri 2 (`src/`), interface en HTML/CSS/JS sans outil de build (`ui/`), embarquée dans l'exe.

```powershell
cargo test
cargo build --release   # → target\release\planche.exe
```

Police : Source Sans 3, d'Adobe, sous licence libre OFL (`ui/polices/LICENCE-SourceSans.txt`). Les icônes sont dessinées pour Passevue.

Installateur à envoyer (un seul fichier, avec `cargo install tauri-cli --locked` une fois pour toutes) :
`node installateur/construire.mjs`. Ce script retire de l'exe le nom du compte Windows ; `cargo tauri build` seul l'y laisserait.
`installateur/` contient aussi les textes de l'installateur et les règles qui protègent le tri. Avant un envoi, augmenter `version` dans
`Cargo.toml` et `tauri.conf.json`. L'identifiant `fr.planche.galerie` ne change jamais : le dossier du tri en vient.
Essai complet (installer, mettre à jour, remplacer Planche, retirer) sur une variante qui ne touche pas à la vraie Planche : `essais/installateur.ps1`.

Essai de l'interface dans la vraie application, sur une petite photothèque fabriquée et des données à part (Node, rien à
installer, moins d'une minute), à relancer avant chaque livraison : `node essais/scenario.mjs`.
`$env:LANGUE = "en"` le joue en anglais, où aucun mot français ne doit paraître à l'écran.
Un autre essai tourne déjà sur ce PC : `PLANCHE_PORT=9710`, sinon l'un piloterait la fenêtre de l'autre.

Voir l'interface seule sans Windows ni compilation (Chromium et Playwright, faux dossier de photos) : `node essais/apercu.mjs sortie/`.

Textes : le français s'écrit dans le code, précédé de `tr`, et l'anglais dans `ui/langue.js`, sous la même phrase. Un oubli s'affiche en
français ; `node essais/textes.mjs`, que le scénario lance aussi, nomme les phrases sans traduction et celles qui ne servent plus.

Tests sur une vraie photothèque : `$env:GALERIE_TEST_ROOT = "C:\chemin"; cargo test -- --ignored`.
Essayer sans toucher aux vraies données : définir `GALERIE_DATA` sur un dossier vide avant de lancer l'exe.
`GALERIE_CARTE=K` limite la recherche de cartes à ce lecteur (`subst K: dossier` en fait un d'un dossier).
