; Ce que Passevue ajoute au script d'installation de Tauri (tauri.conf.json, installerHooks). Rien n'est recopié de Tauri :
; à relire quand tauri-cli change de version, puis relancer essais/installateur.ps1.
;
; Le tri est rangé dans %LOCALAPPDATA%\fr.planche.galerie. D'origine, installer une nouvelle version propose d'abord de
; désinstaller l'ancienne, et cette désinstallation propose d'effacer le tri. Ici, une mise à jour remplace le programme, sans question.

; Les textes sont dans francais.nsh et anglais.nsh ; Windows choisit : français pour un Windows en français, anglais pour tout autre.
!define MUI_WELCOMEPAGE_TEXT "$(accueil)"
!define MUI_DIRECTORYPAGE_TEXT_TOP "$(choixDossier)"
!define MUI_FINISHPAGE_TEXT "$(finie)"
!define MUI_UNCONFIRMPAGE_TEXT_TOP "$(retrait)"

!define MUI_PAGE_CUSTOMFUNCTION_LEAVE ApresAccueil ; prise par la première page, l'accueil
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.DepuisInstallateur

; Inséré par Tauri une fois ses variables et ses constantes déclarées : c'est ici que les fonctions peuvent les lire.
!macro NSIS_HOOK_PREFINISHPAGE
  !undef MUI_FINISHPAGE_NOAUTOCLOSE ; l'installation finie, passer à la dernière page sans un clic de plus

  Function ApresAccueil
    ReadRegStr $0 HKCU "${UNINSTKEY}" "DisplayVersion"
    ${If} $0 != ""
      nsis_tauri_utils::SemverCompare "${VERSION}" $0
      Pop $1
      ${If} $1 = -1
        MessageBox MB_ICONINFORMATION "$(plusRecente)"
        Quit
      ${EndIf}
    ${EndIf}
    ; saute la page « Désinstaller avant d'installer » (0x408 : avancer de deux pages au lieu d'une)
    SendMessage $HWNDPARENT 0x408 2 0
    Abort
  FunctionEnd

  ; Le bouton Précédent mène encore à cette page. Le désinstalleur qu'elle lance tourne sur place (sinon, il se copie dans le
  ; dossier temporaire) : il se passe alors de sa page, donc de la case qui efface le tri, et n'efface rien.
  Function un.DepuisInstallateur
    ${If} $EXEDIR == $INSTDIR
      StrCpy $PassiveMode 1
      StrCpy $UpdateMode 1
    ${EndIf}
  FunctionEnd
!macroend

; Passevue s'est appelée Planche. Pour Windows, un autre nom est un autre programme : sans ce qui suit, les deux resteraient côte à côte.
; $R1 : le dossier de l'ancienne Planche, vide si elle n'est pas installée.
!macro DossierAncien
  StrCpy $R1 ""
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${ANCIENNOM}" "UninstallString"
  ${If} $R0 != ""
    StrCpy $R0 $R0 -1 1 ; sans ses guillemets
    ${GetParent} $R0 $R1
    ${IfNot} ${FileExists} "$R1\uninstall.exe"
    ${OrIf} $R1 == $INSTDIR
      StrCpy $R1 ""
    ${EndIf}
  ${EndIf}
!macroend

; Tauri ne cherche que le programme du dossier d'installation. Planche encore ouverte : la même question, avant de rien copier ;
; sinon, son désinstalleur sans fenêtre la fermerait de force, même pendant une copie de photos.
!macro NSIS_HOOK_PREINSTALL
  !searchreplace ANCIENNOM "${PRODUCTNAME}" "Passevue" "Planche"
  !insertmacro DossierAncien
  ${If} $R1 != ""
    !insertmacro CheckIfAppIsRunning "$R1\planche.exe" "${ANCIENNOM}"
  ${EndIf}
!macroend

; Le désinstalleur reprend la langue notée à l'installation et, sans elle, ouvre une fenêtre « Installer Language ». NSIS ne la note
; qu'en montrant la page d'installation : une installation silencieuse (/S) la note ici.
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "${MANUPRODUCTKEY}" "Installer Language" $LANGUAGE

  ; Windows garde une copie des icônes : sans ces signaux, le Bureau montre encore celle de la version d'avant. D'abord ces deux
  ; fichiers (0x2000 : a changé ; 0x1005 : désigné par son chemin, attendre la prise en compte), puis toutes les icônes (0x08000000).
  System::Call 'shell32::SHChangeNotify(i 0x2000, i 0x1005, w "$INSTDIR\${MAINBINARYNAME}.exe", p 0)'
  System::Call 'shell32::SHChangeNotify(i 0x2000, i 0x1005, w "$DESKTOP\${PRODUCTNAME}.lnk", p 0)'
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0x1000, p 0, p 0)'

  ; L'ancien désinstalleur, lancé sans fenêtre (/S), retire aussi ses raccourcis ; il n'efface le tri que si l'on coche sa case, et
  ; Passevue le reprend tel quel (même identifiant).
  !insertmacro DossierAncien
  ${If} $R1 != ""
    ExecWait '"$R1\uninstall.exe" /S _?=$R1' $R2 ; _? : sur place, sinon il rendrait la main avant d'avoir fini
    ${If} $R2 = 0
      Delete "$R1\uninstall.exe"
      RMDir "$R1"
      DeleteRegKey HKCU "${MANUKEY}\${ANCIENNOM}"
    ${EndIf}
  ${EndIf}
!macroend
