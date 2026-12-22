# Message à envoyer aux testeurs

À copier dans un message, avec un **lien** vers le fichier (Drive, OneDrive…) : les messageries refusent les `.exe` en pièce jointe.
Le fichier : celui que donne `node installateur/construire.mjs`. Il parle français sur un Windows en français, anglais ailleurs ; Passevue
aussi, au premier lancement. Version anglaise du message : plus bas.

---

Bonjour ! Voici Passevue, une application Windows pour trier ses photos et garder les meilleures.

**À vérifier d'abord.** Ouvrir *Sécurité Windows*, puis *Contrôle des applications et du navigateur*. Si le *Contrôle intelligent
des applications* est « Activé », Windows refusera Passevue, qui n'est pas encore signée : ne pas couper cette protection, me
prévenir. Si la ligne n'existe pas, ou si elle dit « Désactivé » ou « Évaluation », on peut continuer.

**Installer** (Windows 10 ou 11, sans mot de passe administrateur)
1. Télécharger le fichier : LIEN
2. Le navigateur peut dire que le fichier est rarement téléchargé : choisir « Conserver ».
3. Double-clic. Si Windows affiche « Windows a protégé votre ordinateur », c'est normal pour une application nouvelle :
   « Informations complémentaires », puis « Exécuter quand même ». Pas de bouton « Exécuter quand même » ? S'arrêter là et me prévenir.
4. Suivant, Suivant, puis Fermer à la dernière page. Passevue s'ouvre, et se retrouve ensuite dans le menu Démarrer.

**Ce qui est installé.** Le programme, pour ce compte Windows seulement. S'il manque sur le PC, le composant WebView2 de Microsoft
est téléchargé en même temps (il faut alors Internet).

**Les photos** restent où elles sont et ne quittent pas l'ordinateur. Passevue utilise le composant WebView2 de Windows, que
Microsoft met à jour par Internet. Aucun compte à créer. Favoris, tri et titres sont rangés à part, dans
`%LOCALAPPDATA%\fr.planche.galerie` (à coller dans la barre d'adresse de l'explorateur). Copier ce dossier, c'est les sauvegarder.

**Étoiles et tri.** Touches `1` à `5` pour les étoiles, `0` pour les enlever. Celles d'un RAW vont dans un petit fichier `.xmp` à côté de
lui, celui que Lightroom utilise ; la photo n'est pas modifiée. À la première photo notée, Passevue montre comment les faire apparaître dans
Lightroom ou Lightroom Classic. **Lightroom Classic n'a pas encore été essayé** : le faire d'abord sur des photos sans retouches, et me
dire si les étoiles arrivent. « Trier par », dans une collection : les plus récentes, les plus anciennes, ou le nombre d'étoiles.

**Nouvelle version.** Lancer le nouveau fichier, c'est tout : favoris, tri et titres restent.

**Désinstaller.** Paramètres, Applications, Applications installées, Passevue, Désinstaller. Favoris et tri restent sur le PC, sauf si
l'on coche « Effacer aussi mes favoris, mon tri et mes titres (définitif) ». Les photos ne sont jamais touchées.

**Pour revenir vers moi :** ce qui a bloqué, ce qui a surpris, avec une capture d'écran si possible. Merci !

---

Hi! This is Passevue, a Windows app for culling photos and keeping the best ones.

**Check this first.** Open *Windows Security*, then *App & browser control*. If *Smart App Control* is “On”, Windows will block Passevue,
which is not signed yet: please leave that protection on and let me know. If it is “Off” or “Evaluation”, or not there at all, go ahead.

**Install** (Windows 10 or 11, no administrator password needed)
1. Download the file: LINK
2. The browser may say the file is not commonly downloaded: choose “Keep”.
3. Double-click it. “Windows protected your PC” is normal for a new app: “More info”, then “Run anyway”. No “Run anyway” button? Stop
   there and let me know.
4. Next, Next, then Finish on the last page. Passevue opens, and is in the Start menu from then on. If the WebView2 component from
   Microsoft is missing, it is downloaded at the same time (this needs an Internet connection).

**Your photos** stay where they are, are never changed and never leave the computer. No account needed. Favorites, marks and titles are
kept separately, in `%LOCALAPPDATA%\fr.planche.galerie`: copy that folder to back them up.

**Stars and sorting.** Press `1` to `5` to rate, `0` to clear. Stars given to a RAW file go into a small `.xmp` file next to it, the one
Lightroom uses. The first time, Passevue shows how to make them appear in Lightroom or Lightroom Classic. **Lightroom Classic has not
been tested yet**: please try it on unedited photos first, and tell me whether the stars show up. “Sort by”, in a collection: newest
first, oldest first, or star rating.

**New version.** Just run the new file: favorites, marks and titles stay.

**Uninstall.** Settings, Apps, Installed apps, Passevue, Uninstall. Favorites and marks stay on the PC unless “Also erase my favorites,
marks and titles (permanent)” is ticked. Photos are never touched.

**What I would like to hear:** what got in the way, what was surprising, with a screenshot if possible. Thank you!
