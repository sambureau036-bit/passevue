# Installe, met à jour et retire pour de vrai une VARIANTE de Passevue (« Passevue Essai », autre identifiant, autres données), en
# cliquant dans ses fenêtres, puis vérifie qu'il n'en reste rien. Moins d'une minute ; ne rien toucher pendant ce temps.
# Windows en français : ailleurs, l'installateur parle anglais et ce script n'y reconnaît rien.
#   node installateur/construire.mjs --essai 0.2.0      puis mettre le fichier obtenu de côté, et la même chose avec 0.2.1
#   pwsh essais/installateur.ps1 -Ancien <…0.2.0…exe> -Nouveau <…0.2.1…exe> [-Captures <dossier>] [-Planche <…>]
#   -Planche : la variante d'avant le changement de nom (construire.mjs --essai 0.2.0 Planche) ; vérifie que Passevue la remplace.
param([Parameter(Mandatory)][string]$Ancien, [Parameter(Mandatory)][string]$Nouveau, [string]$Captures, [string]$Planche)
$ErrorActionPreference = 'Stop'
$nom = 'Passevue Essai'; $ancienNom = 'Planche Essai'
$dossier = "$env:LOCALAPPDATA\$nom"
$donnees = "$env:LOCALAPPDATA\fr.planche.essai-installateur"
$cle = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$nom"
$editeur = "HKCU:\Software\Sam Bureau Photo\$nom"
$traces = $dossier, $donnees, "$env:APPDATA\fr.planche.essai-installateur", $cle, $editeur,
  "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\$nom.lnk", "$([Environment]::GetFolderPath('Desktop'))\$nom.lnk"
$tracesPlanche = "$env:LOCALAPPDATA\$ancienNom", ($cle -replace 'Passevue', 'Planche'), ($editeur -replace 'Passevue', 'Planche'),
  ($traces[5] -replace 'Passevue', 'Planche'), ($traces[6] -replace 'Passevue', 'Planche')

Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Fen {
  delegate bool Cb(IntPtr h, IntPtr l);
  [DllImport("user32")] static extern bool EnumWindows(Cb f, IntPtr l);
  [DllImport("user32")] static extern bool EnumChildWindows(IntPtr p, Cb f, IntPtr l);
  [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr h, int m, IntPtr n, StringBuilder s);
  [DllImport("user32")] public static extern IntPtr SendMessage(IntPtr h, int m, IntPtr w, IntPtr l);
  [DllImport("user32")] public static extern bool PostMessage(IntPtr h, int m, IntPtr w, IntPtr l);
  [DllImport("user32")] public static extern bool GetWindowRect(IntPtr h, int[] r);
  [DllImport("user32")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, int f);
  static string Classe(IntPtr h) { var s = new StringBuilder(99); GetClassName(h, s, 99); return s.ToString(); }
  public static string Texte(IntPtr h) { var s = new StringBuilder(2000); SendMessage(h, 0xD, (IntPtr)2000, s); return s.ToString(); }
  // les boîtes de Windows (installateur, message) dont le titre porte ce nom
  public static List<IntPtr> Boites(string nom) { var l = new List<IntPtr>();
    EnumWindows((h, _) => { if (IsWindowVisible(h) && Classe(h) == "#32770" && Texte(h).Contains(nom)) l.Add(h); return true; }, IntPtr.Zero); return l; }
  public static List<IntPtr> Enfants(IntPtr p) { var l = new List<IntPtr>(); EnumChildWindows(p, (h, _) => { if (IsWindowVisible(h)) l.Add(h); return true; }, IntPtr.Zero); return l; }
}
'@

function Verifie($quoi, [bool]$vrai) { if (-not $vrai) { throw "RATÉ : $quoi" }; "ok  $quoi" }
function Textes($h) { ([Fen]::Enfants($h) | ForEach-Object { [Fen]::Texte($_) }) -join ' | ' }
function Photographie($h, $fichier) {
  $r = [int[]]::new(4); [void][Fen]::GetWindowRect($h, $r)
  $image = [Drawing.Bitmap]::new($r[2] - $r[0], $r[3] - $r[1]); $g = [Drawing.Graphics]::FromImage($image); $dc = $g.GetHdc()
  [void][Fen]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc); $image.Save($fichier)
}
$script:n = 0
# Attend une fenêtre de la variante qui montre ce texte, et la rend (seul $script:vu garde ses textes).
function Attend($motif, $secondes = 60) {
  for ($fin = (Get-Date).AddSeconds($secondes); (Get-Date) -lt $fin; Start-Sleep -Milliseconds 200) {
    foreach ($h in [Fen]::Boites($nom)) {
      $script:vu = Textes $h
      if ($script:vu -match $motif) {
        Start-Sleep -Milliseconds 300
        if ($Captures) { $script:n++; Photographie $h (Join-Path $Captures ('{0:00}.png' -f $script:n)) }
        return $h
      }
    }
  }
  throw "fenêtre jamais vue : $motif ; dernière : $script:vu"
}
function Clique($h, $bouton) { [void][Fen]::PostMessage($h, 0x111, [IntPtr]$bouton, [IntPtr]::Zero); Start-Sleep -Milliseconds 500 } # 1 suivant ou OK, 2 OK s'il est seul, 3 précédent
function Case($h, $texte) { [Fen]::Enfants($h) | Where-Object { [Fen]::Texte($_) -like $texte } | Select-Object -First 1 }
function Cochee($c) { [Fen]::SendMessage($c, 0xF0, [IntPtr]::Zero, [IntPtr]::Zero) -eq 1 }
function Coche($c, $etat) { [void][Fen]::SendMessage($c, 0xF1, [IntPtr]$etat, [IntPtr]::Zero) }
function Ouvertes { @(Get-Process planche -ErrorAction Ignore | Where-Object Path -eq "$dossier\planche.exe") }
function Attend-Que($quoi, [scriptblock]$test, $secondes = 30) {
  for ($fin = (Get-Date).AddSeconds($secondes); (Get-Date) -lt $fin; Start-Sleep -Milliseconds 200) { if (& $test) { return "ok  $quoi" } }
  throw "RATÉ : $quoi"
}
function Version { (Get-ItemProperty $cle).DisplayVersion }
function Tri { (Get-FileHash "$donnees\state.json").Hash }
function Reste { @($traces + $tracesPlanche | Where-Object { Test-Path $_ }) }
$vraiEtat = "$env:LOCALAPPDATA\fr.planche.galerie\state.json"
$avant = if (Test-Path $vraiEtat) { (Get-FileHash $vraiEtat).Hash }

# ---------- garde-fous : jamais un paquet qui porterait le vrai nom
foreach ($f in $Ancien, $Nouveau) { Verifie "$(Split-Path $f -Leaf) est bien une variante d'essai" ((Get-Item $f).VersionInfo.ProductName.Trim() -eq $nom) }
Verifie 'aucune trace d''un essai précédent (sinon : fermer l''installateur, désinstaller « Passevue Essai » et « Planche Essai »)' ((Reste).Count -eq 0)
if ($Captures) { [void](New-Item -ItemType Directory -Force $Captures) }

# ---------- première installation, à la main
$p = Start-Process $Ancien -PassThru
$h = Attend 'sans droits d.administrateur'
Clique $h 1
$h = Attend 'Dossier d.installation'
Clique $h 1
$h = Attend 'raccourci sur le Bureau'
$octets = [IO.File]::ReadAllBytes("$dossier\planche.exe"); $texte = [Text.Encoding]::Latin1.GetString($octets)
# l'identifiant est suivi des règles de la page ; seul, « fr.planche.galerie » n'est que le dossier que scan.rs ne prend pas pour des photos
Verifie 'le programme installé ignore l''identifiant de la vraie Passevue' ($texte -notmatch 'fr\.planche\.galeriedefault-src' -and $texte -match 'fr\.planche\.essai-installateurdefault-src')
Verifie 'le raccourci du Bureau est proposé' (Cochee (Case $h '*raccourci sur le Bureau'))
Clique $h 1
Attend-Que 'Passevue s''ouvre à la fin' { (Ouvertes).Count -eq 1 }
Attend-Que 'ses données vont dans son propre dossier' { Test-Path "$donnees\EBWebView" }
Verifie 'menu Démarrer, Bureau, liste des applications' ((Test-Path $traces[5]) -and (Test-Path $traces[6]) -and (Version) -eq '0.2.0' -and (Get-ItemProperty $cle).Publisher -eq 'Sam Bureau Photo')
Start-Sleep 2
Ouvertes | Stop-Process
Attend-Que 'fermée' { (Ouvertes).Count -eq 0 }
'{"root":null,"photos":{"plage/A0001.ARW":{"fav":true,"flag":1}},"shoots":{}}' | Set-Content "$donnees\state.json" -NoNewline
$tri = Tri

# ---------- mise à jour, Passevue encore ouverte
Start-Process "$dossier\planche.exe"
Attend-Que 'Passevue ouverte pendant la mise à jour' { (Ouvertes).Count -eq 1 -and (Ouvertes)[0].MainWindowHandle -ne 0 }
$p = Start-Process $Nouveau -PassThru
Clique (Attend 'elle est mise à jour') 1
$h = Attend 'Dossier d.installation|Retirer l.ancien'
Verifie 'aucune question sur l''ancienne version' ($script:vu -notmatch 'Retirer')
Clique $h 1
$h = Attend 'est encore ouverte'
Clique $h 1
$h = Attend 'raccourci sur le Bureau'
Verifie 'Passevue a été fermée' ((Ouvertes).Count -eq 0)
Coche (Case $h 'Lancer*') 0
Clique $h 1
$p.WaitForExit()
Verifie 'nouvelle version, tri intact' ((Version) -eq '0.2.1' -and (Tri) -eq $tri)

# ---------- par le bouton Précédent : l'ancienne question de Tauri, mais rien n'est proposé ni effacé
$p = Start-Process $Nouveau -PassThru
Clique (Attend 'elle est mise à jour') 1
Clique (Attend 'Dossier d.installation') 3
$h = Attend 'Retirer le programme'
$c = Case $h 'Retirer le programme*'
Coche (Case $h 'Réinstaller') 0; Coche $c 1
Clique $h 1
$h = Attend 'Dossier d.installation|Effacer aussi'
Verifie 'désinstallation sans la case qui efface' ($script:vu -notmatch 'Effacer aussi' -and (Tri) -eq $tri -and -not (Test-Path $cle))
Clique $h 1
$h = Attend 'raccourci sur le Bureau'
Coche (Case $h 'Lancer*') 0
Clique $h 1
$p.WaitForExit()
Verifie 'réinstallée, tri intact' ((Version) -eq '0.2.1' -and (Tri) -eq $tri)

# ---------- une version plus ancienne est refusée
$p = Start-Process $Ancien -PassThru
Clique (Attend 'elle est mise à jour') 1
Clique (Attend 'plus récente') 2
$p.WaitForExit()
Verifie 'version plus ancienne refusée' ((Version) -eq '0.2.1' -and (Tri) -eq $tri)

# ---------- désinstallation : la case est décochée, le tri reste
function Desinstalle { Start-Process (Get-ItemProperty $cle).UninstallString.Trim('"'); Attend 'Effacer aussi' }
$h = Desinstalle
$c = Case $h 'Effacer aussi*'
Verifie 'case décochée d''avance' (-not (Cochee $c))
Clique $h 1
Attend-Que 'programme, raccourcis et entrée retirés' { -not (Test-Path $dossier) -and -not (Test-Path $cle) -and -not (Test-Path $traces[5]) -and -not (Test-Path $traces[6]) }
Clique (Attend 'désinstallé|terminé') 1
Verifie 'le tri est toujours là' ((Tri) -eq $tri)

# ---------- réinstallation silencieuse, puis désinstallation case cochée : plus rien
Remove-ItemProperty $editeur 'Installer Language' # comme si rien n'avait jamais été installé : la langue doit être notée sans fenêtre
$p = Start-Process $Nouveau '/S' -PassThru -Wait
Verifie 'langue notée : la désinstallation ne la demandera pas' ((Get-ItemProperty $editeur).'Installer Language' -eq 1036)
Verifie 'réinstallée, le tri est retrouvé' ((Version) -eq '0.2.1' -and (Tri) -eq $tri)
$h = Desinstalle
Coche (Case $h 'Effacer aussi*') 1
Clique $h 1
Attend-Que 'plus aucune trace : dossiers, raccourcis, registre' { (Reste).Count -eq 0 }
Clique (Attend 'désinstallé|terminé') 1

# ---------- l'ancien nom : Passevue remplace Planche, encore ouverte, et reprend son tri
if ($Planche) {
  Verifie "$(Split-Path $Planche -Leaf) est bien une variante d'essai" ((Get-Item $Planche).VersionInfo.ProductName.Trim() -eq $ancienNom)
  $p = Start-Process $Planche '/S' -PassThru -Wait
  Verifie 'Planche Essai installée, avec ses raccourcis' (@($tracesPlanche | Where-Object { Test-Path $_ }).Count -eq 5)
  [void](New-Item -ItemType Directory -Force $donnees)
  '{"root":null,"photos":{"plage/A0001.ARW":{"fav":true,"flag":1}},"shoots":{}}' | Set-Content "$donnees\state.json" -NoNewline
  $ouverte = Start-Process "$($tracesPlanche[0])\planche.exe" -PassThru
  Attend-Que 'Planche Essai ouverte' { $ouverte.Refresh(); $ouverte.MainWindowHandle -ne 0 }
  $tri = Tri
  $p = Start-Process $Nouveau -PassThru
  Clique (Attend 'sans droits d.administrateur') 1
  Clique (Attend 'Dossier d.installation') 1
  $h = Attend 'est encore ouverte|raccourci sur le Bureau'
  Verifie 'la question habituelle avant de fermer Planche Essai, et rien de copié' ($script:vu -match "$ancienNom est encore ouverte" -and -not $ouverte.HasExited -and -not (Test-Path "$dossier\planche.exe"))
  Clique $h 1
  $h = Attend 'raccourci sur le Bureau'
  Verifie 'Planche Essai a été fermée' $ouverte.HasExited
  Coche (Case $h 'Lancer*') 0
  Clique $h 1
  $p.WaitForExit()
  Verifie 'Passevue Essai installée, tri repris' ((Version) -eq '0.2.1' -and (Tri) -eq $tri)
  Verifie 'plus rien de Planche Essai' (@($tracesPlanche | Where-Object { Test-Path $_ }).Count -eq 0)
  Verifie 'les raccourcis de Passevue Essai sont là' ((Test-Path $traces[5]) -and (Test-Path $traces[6]))
  $h = Desinstalle
  Coche (Case $h 'Effacer aussi*') 1
  Clique $h 1
  Attend-Que 'plus aucune trace des deux' { (Reste).Count -eq 0 }
  Clique (Attend 'désinstallé|terminé') 1
}
if ($avant) { Verifie 'le tri de la vraie Passevue n''a pas bougé' ((Get-FileHash $vraiEtat).Hash -eq $avant) }
'Tout est bon.'
