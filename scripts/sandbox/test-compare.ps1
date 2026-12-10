<#
.SYNOPSIS
    Test lokalny części porównującej migawki (TpSnapshot.psm1) na sztucznych katalogach
    i sztucznych plikach .reg w D:\DevCache\temp\tp-sandbox-selftest. Nie dotyka rejestru,
    instalatora ani Sandbox. Kod wyjścia 0 = wszystkie sprawdzenia zaliczone.
#>
[CmdletBinding()]
param([string]$Root = 'D:\DevCache\temp\tp-sandbox-selftest')

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $Root.StartsWith('D:\DevCache\temp\', [StringComparison]::OrdinalIgnoreCase)) { throw "Tylko w D:\DevCache\temp: $Root" }
Import-Module (Join-Path $PSScriptRoot 'TpSnapshot.psm1') -Force

$script:ok = 0; $script:bad = 0
function Check([string]$What, [bool]$Cond) {
    if ($Cond) { $script:ok++; Write-Host "  OK    $What" } else { $script:bad++; Write-Host "  BŁĄD  $What" -ForegroundColor Red }
}
function Touch([string]$Path, [string]$Text = 'x') {
    New-Item -ItemType Directory -Force (Split-Path $Path) | Out-Null
    Set-Content -LiteralPath $Path -Value $Text -Encoding ASCII
}
function Paths($list) { @($list | ForEach-Object { $_.Path.Substring($Root.Length) }) }

if (Test-Path $Root) { Remove-Item -Recurse -Force $Root }
$U = "$Root\Users\Nauczyciel"
$U2 = "$Root\Users\Uczen2"
$PF = "$Root\Program Files"
$PD = "$Root\ProgramData"
$roots = @("$U\AppData", "$U\Desktop", "$U2\AppData", $PF, $PD)

# Stan „przed instalacją”: system z innymi programami.
Touch "$PF\Inny Program\inny.exe"
Touch "$U\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Inny.lnk"
Touch "$U\AppData\Local\Temp\cos.tmp"
Touch "$U\AppData\Roaming\TeacherPlayground\plik.txt"   # istniał przed instalacją – bez różnicy
Touch "$U2\AppData\Roaming\Microsoft\x.dat"
New-Item -ItemType Directory -Force "$U\Desktop" | Out-Null
$junctionTarget = "$Root\cel-dowiazania"
Touch "$junctionTarget\nie-ruszac.txt"

function Snap { New-TpSnapshot -Roots $roots }

Write-Host '== 1. System plików: czysta deinstalacja = brak błędów'
$before = Snap
# Instalacja i użycie
Touch "$U\AppData\Local\Programs\TeacherPlay\TeacherPlay.exe" 'MZ'
Touch "$U\AppData\Local\Programs\TeacherPlay\versions\0.1.0\teacherplay-app.exe" 'MZ'
Touch "$U\Desktop\TeacherPlay.lnk" 'L'
Touch "$U\AppData\Roaming\TeacherPlay\teacherplay.db" 'db'
Touch "$U\AppData\Roaming\TeacherPlay\library\$('a' * 64).wav" 'RIFF'
$mid = Snap
Check 'migawka widzi pliki TeacherPlay po instalacji' (@(Compare-TpSnapshot $before $mid | Where-Object { $_.Path -match 'TeacherPlay\\' }).Count -ge 5)
# Deinstalacja usuwa wszystko + szum systemu + log deinstalacji
Remove-Item -Recurse -Force "$U\AppData\Local\Programs\TeacherPlay", "$U\AppData\Roaming\TeacherPlay", "$U\Desktop\TeacherPlay.lnk"
Touch "$U\AppData\Local\Temp\Uninstall Log 2026-12-10.txt" 'log'
Touch "$U\AppData\Local\Microsoft\Windows\Explorer\iconcache_32.db" 'cache'
Touch "$U\AppData\Local\Temp\nowy-szum.tmp"
Set-Content "$PF\Inny Program\inny.exe" 'zmieniony' -Encoding ASCII
$after = Snap
$r = Test-TpResidue -Before $before -After $after
Check 'wynik: ZALICZONY' $r.Passed
Check 'brak błędów' ($r.Fail.Count -eq 0)
Check 'log deinstalacji w TEMP = dozwolony' ((Paths $r.Allowed) -contains '\Users\Nauczyciel\AppData\Local\Temp\Uninstall Log 2026-12-10.txt')
Check 'iconcache = ślad Windows' (@(Paths $r.WindowsTrace | Where-Object { $_ -like '*iconcache*' }).Count -eq 1)
Check 'zmiana innego programu = szum' ((Paths $r.Noise) -contains '\Program Files\Inny Program\inny.exe')

Write-Host '== 2. Pozostałości = błąd (pliki, katalogi, skrót, dane drugiego profilu, ProgramData)'
Touch "$U\AppData\Roaming\TeacherPlay\library\$('b' * 64).mp3" 'ID3'
Touch "$U\Desktop\TeacherPlay.lnk" 'L'
Touch "$U2\AppData\Roaming\TeacherPlay\teacherplay.db" 'db'
New-Item -ItemType Directory -Force "$PD\TeacherPlay\versions" | Out-Null
Touch "$U\AppData\Local\Temp\TeacherPlay-update\x.tmp"
$after2 = Snap
$r2 = Test-TpResidue -Before $before -After $after2
$f = Paths $r2.Fail
Check 'wynik: NIEZALICZONY' (-not $r2.Passed)
foreach ($p in '\Users\Nauczyciel\AppData\Roaming\TeacherPlay\library', '\Users\Nauczyciel\Desktop\TeacherPlay.lnk',
    '\Users\Uczen2\AppData\Roaming\TeacherPlay\teacherplay.db', '\ProgramData\TeacherPlay\versions', '\Users\Nauczyciel\AppData\Local\Temp\TeacherPlay-update\x.tmp') {
    Check "błąd: $p" ($f -contains $p)
}

Write-Host '== 3. /KEEPAUDIO: oczekiwana tylko library\ + README.txt'
$dataRe = '\\Users\\[^\\]+\\AppData\\Roaming\\TeacherPlay'
$keepAudio = @("$dataRe$", "$dataRe\\library$", "$dataRe\\library\\[^\\]+$")
$mustAudio = @("$dataRe\\library\\README\.txt$", "$dataRe\\library\\[0-9a-f]{64}\.[a-z0-9]+$")
Remove-Item -Recurse -Force "$U2\AppData\Roaming\TeacherPlay", "$PD\TeacherPlay", "$U\Desktop\TeacherPlay.lnk", "$U\AppData\Local\Temp\TeacherPlay-update"
Touch "$U\AppData\Roaming\TeacherPlay\library\README.txt" 'pliki dźwiękowe'
$after3 = Snap
$r3 = Test-TpResidue -Before $before -After $after3 -Expected $keepAudio -MustRemain $mustAudio
Check 'wynik: ZALICZONY' $r3.Passed
Check 'oczekiwane: katalog, library, nagranie, README (4)' ($r3.Expected.Count -eq 4)
Touch "$U\AppData\Roaming\TeacherPlay\teacherplay.db" 'db'   # baza nie może zostać przy /KEEPAUDIO
$r3b = Test-TpResidue -Before $before -After (Snap) -Expected $keepAudio -MustRemain $mustAudio
Check 'baza przy /KEEPAUDIO = błąd' ((-not $r3b.Passed) -and ((Paths $r3b.Fail) -contains '\Users\Nauczyciel\AppData\Roaming\TeacherPlay\teacherplay.db'))
Remove-Item "$U\AppData\Roaming\TeacherPlay\library\README.txt"
Remove-Item "$U\AppData\Roaming\TeacherPlay\teacherplay.db"
$r3c = Test-TpResidue -Before $before -After (Snap) -Expected $keepAudio -MustRemain $mustAudio
Check 'brak README = niezaliczony (brak oczekiwanej pozostałości)' ((-not $r3c.Passed) -and $r3c.MissingExpected.Count -eq 1)

Write-Host '== 4. /KEEPCONFIG: zostają baza, snapshots, logs; library\ i cache\ = błąd'
Remove-Item -Recurse -Force "$U\AppData\Roaming\TeacherPlay"
$keepCfg = @("$dataRe$", "$dataRe\\(?!library(\\|$)|cache(\\|$))[^\\]+(\\.*)?$")
Touch "$U\AppData\Roaming\TeacherPlay\teacherplay.db" 'db'
Touch "$U\AppData\Roaming\TeacherPlay\snapshots\0.1.0\teacherplay.db" 'db'
Touch "$U\AppData\Roaming\TeacherPlay\logs\a.log" 'log'
$r4 = Test-TpResidue -Before $before -After (Snap) -Expected $keepCfg -MustRemain @("$dataRe\\teacherplay\.db$")
Check 'wynik: ZALICZONY' $r4.Passed
Touch "$U\AppData\Roaming\TeacherPlay\cache\x.peaks" 'TPPK'
$r4b = Test-TpResidue -Before $before -After (Snap) -Expected $keepCfg -MustRemain @("$dataRe\\teacherplay\.db$")
Check 'cache\ przy /KEEPCONFIG = błąd' ((-not $r4b.Passed) -and ((Paths $r4b.Fail) -contains '\Users\Nauczyciel\AppData\Roaming\TeacherPlay\cache'))

Write-Host '== 5. Dowiązanie (junction) – nie wchodzimy do celu'
Remove-Item -Recurse -Force "$U\AppData\Roaming\TeacherPlay"
$b5 = Snap
cmd /c mklink /J "$U\AppData\Roaming\TeacherPlay" "$junctionTarget" | Out-Null
$a5 = Snap
$d5 = @(Compare-TpSnapshot $b5 $a5)
Check 'junction = jeden wpis „L”, bez zawartości celu' ($d5.Count -eq 1 -and $d5[0].After -eq 'L')
cmd /c rmdir "$U\AppData\Roaming\TeacherPlay" | Out-Null
Check 'cel dowiązania nietknięty' (Test-Path "$junctionTarget\nie-ruszac.txt")

Write-Host '== 5b. Katalogi przycinane (WindowsApps, Defender) – sam wpis, bez zawartości'
Touch "$PF\WindowsApps\Pakiet_1.0\app.exe" 'MZ'
Touch "$PD\Microsoft\Windows Defender\Scans\History\x.bin" 'D'
$s5 = Snap
Check 'WindowsApps: katalog jest, zawartości brak' ($s5.Map.ContainsKey("$PF\WindowsApps") -and -not $s5.Map.ContainsKey("$PF\WindowsApps\Pakiet_1.0"))
Check 'Defender: katalog jest, zawartości brak' ($s5.Map.ContainsKey("$PD\Microsoft\Windows Defender") -and -not $s5.Map.ContainsKey("$PD\Microsoft\Windows Defender\Scans"))
Check '-NoPrune widzi zawartość' ((New-TpSnapshot -Roots $roots -NoPrune).Map.ContainsKey("$PF\WindowsApps\Pakiet_1.0\app.exe"))
Check 'czasy części migawki zwrócone' ($null -ne $s5.FsSeconds -and $null -ne $s5.RegParseSeconds)
Remove-Item -Recurse -Force "$PF\WindowsApps", "$PD\Microsoft"

Write-Host '== 6. Zmiana treści pliku TeacherPlay wykrywana skrótem SHA-256 (ten sam rozmiar i czas)'
Touch "$U\AppData\Roaming\TeacherPlay\settings.txt" 'AAAA'
$t = (Get-Item "$U\AppData\Roaming\TeacherPlay\settings.txt").LastWriteTimeUtc
$b6 = Snap
Set-Content "$U\AppData\Roaming\TeacherPlay\settings.txt" 'BBBB' -Encoding ASCII
(Get-Item "$U\AppData\Roaming\TeacherPlay\settings.txt").LastWriteTimeUtc = $t
$d6 = @(Compare-TpSnapshot $b6 (Snap))
Check 'zmiana wykryta' ($d6.Count -eq 1 -and $d6[0].Change -eq 'Changed')
Remove-Item -Recurse -Force "$U\AppData\Roaming\TeacherPlay"

Write-Host '== 7. Rejestr (sztuczne pliki .reg w formacie `reg export`, UTF-16)'
$guid = '87809283-704B-4EC6-9186-2BB2F7D5C21C'
$hexPath = (([Text.Encoding]::Unicode.GetBytes('C:\Users\N\AppData\Local\Programs\TeacherPlay\TeacherPlay.exe' + [char]0)) | ForEach-Object { '{0:x2}' -f $_ }) -join ','
$hexLines = @()
$parts = $hexPath -split ','
for ($i = 0; $i -lt $parts.Count; $i += 20) { $hexLines += ($parts[$i..([math]::Min($i + 19, $parts.Count - 1))] -join ',') }
$hexValue = '"Ikona"=hex(2):' + ($hexLines -join ",\`r`n  ")
# Duża wartość binarna (wiele linii) w obcym kluczu – parser ją przewija bez składania.
$binLines = @(1..400 | ForEach-Object { (@(1..25) | ForEach-Object { '5a' }) -join ',' })
$binValue = '"Duza"=hex:' + ($binLines -join ",\`r`n  ") + "`r`n" + '"Sciezka"="C:\\Programy\\TeacherPlay\\x.exe"'
$regBefore = @'
Windows Registry Editor Version 5.00

[HKEY_CURRENT_USER\Software\Inny]
"Wartosc"="1"

[HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\InnyProgram]
"DisplayName"="Inny"

[HKEY_CURRENT_USER\Software\Classes\.mp3\OpenWithProgids]
"WMP11.AssocFile.MP3"=hex(0):

'@
$regInstalled = $regBefore + @"
[HKEY_CURRENT_USER\Software\TeacherPlay]
"Language"="pl"

[HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\{$guid}_is1]
"DisplayName"="TeacherPlay"
"Inno Setup: App Path"="C:\\Users\\N\\AppData\\Local\\Programs\\TeacherPlay"

[HKEY_CURRENT_USER\Software\Classes\.mp3\OpenWithProgids]
"TeacherPlay.mp3"=hex(0):

[HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run]
"CosBezNazwy"="C:\\x.exe"

[HKEY_CURRENT_USER\Software\Inny\Skrot]
$hexValue

[HKEY_CURRENT_USER\Software\Inny\Binarne]
$binValue

[HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\AppSwitched]
"TeacherPlay.TeacherPlay"=dword:00000001

"@
# Po deinstalacji: zostaje wartość z TeacherPlay.exe w hex(2) w obcym kluczu (błąd) i ślad
# Windows (FeatureUsage – informacyjnie); reszta usunięta.
$regAfter = $regBefore + @"
[HKEY_CURRENT_USER\Software\Inny\Skrot]
$hexValue

[HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\AppSwitched]
"TeacherPlay.TeacherPlay"=dword:00000001

"@
$files = @{}
foreach ($n in 'before', 'installed', 'after') {
    $files[$n] = "$Root\reg-$n.reg"
    $text = switch ($n) { 'before' { $regBefore } 'installed' { $regInstalled } 'after' { $regAfter } }
    [IO.File]::WriteAllText($files[$n], $text.Replace("`r`n", "`n").Replace("`n", "`r`n"), [Text.Encoding]::Unicode)
}
$rb = New-TpSnapshot -RegFiles $files['before']
$ri = New-TpSnapshot -RegFiles $files['installed']
$ra = New-TpSnapshot -RegFiles $files['after']
Check 'klucz obcy bez TeacherPlay pominięty w migawce' (-not $rb.Map.ContainsKey('HKEY_CURRENT_USER\Software\Inny'))
Check 'Uninstall zapisany w całości (obcy wpis widoczny)' ($rb.Map.ContainsKey('HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\InnyProgram\\:DisplayName'))
$di = @(Compare-TpSnapshot $rb $ri)
Check 'po instalacji: klucz TeacherPlay, wpis deinstalacji, OpenWithProgids, Run' (
    ($di.Path -contains 'HKEY_CURRENT_USER\Software\TeacherPlay\\:Language') -and
    ($di.Path -contains "HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\{$guid}_is1\\:DisplayName") -and
    ($di.Path -contains 'HKEY_CURRENT_USER\Software\Classes\.mp3\OpenWithProgids\\:TeacherPlay.mp3') -and
    ($di.Path -contains 'HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run\\:CosBezNazwy'))
Check 'duża wartość binarna pominięta, następna wartość tekstowa wykryta' ((-not $ri.Map.ContainsKey('HKEY_CURRENT_USER\Software\Inny\Binarne\\:Duza')) -and
    ($ri.Map['HKEY_CURRENT_USER\Software\Inny\Binarne\\:Sciezka'] -like '*TeacherPlay*'))
Check 'REG_EXPAND_SZ (hex(2), kilka linii) zdekodowany' ($ri.Map['HKEY_CURRENT_USER\Software\Inny\Skrot\\:Ikona'] -like '*TeacherPlay\TeacherPlay.exe*')
$r7 = Test-TpResidue -Before $rb -After $ra
Check 'rejestr: NIEZALICZONY przez wartość w obcym kluczu' ((-not $r7.Passed) -and (@($r7.Fail.Path) -contains 'HKEY_CURRENT_USER\Software\Inny\Skrot\\:Ikona'))
Check 'FeatureUsage = ślad Windows' (@($r7.WindowsTrace | Where-Object { $_.Path -like '*FeatureUsage*' }).Count -ge 1)
$r7b = Test-TpResidue -Before $rb -After $rb
Check 'rejestr bez zmian = ZALICZONY' $r7b.Passed

Write-Host '== 7b. Lista skoków TeacherPlay (P2-D1)'
$jlFiles = @(Get-TpJumpListFiles -Roaming "$U\AppData\Roaming")
Check 'nazwa listy skoków = skrót AppUserModelID (ae097f1ec3460450)' (($jlFiles[0] -like '*\AutomaticDestinations\ae097f1ec3460450.automaticDestinations-ms') -and
    ($jlFiles[1] -like '*\CustomDestinations\ae097f1ec3460450.customDestinations-ms'))
$b7 = Snap
foreach ($f in $jlFiles) { Touch $f 'JL' }
Touch "$U\AppData\Roaming\Microsoft\Windows\Recent\AutomaticDestinations\f01b4d95cf55d32a.automaticDestinations-ms" 'JL'
Touch "$U\AppData\Roaming\Microsoft\Windows\Recent\tone.wav.lnk" 'L'
$r7c = Test-TpResidue -Before $b7 -After (Snap)
$f7 = Paths $r7c.Fail
Check 'pozostała lista skoków = błąd (oba pliki)' ((-not $r7c.Passed) -and ($f7 -contains '\Users\Nauczyciel\AppData\Roaming\Microsoft\Windows\Recent\AutomaticDestinations\ae097f1ec3460450.automaticDestinations-ms') -and
    ($f7 -contains '\Users\Nauczyciel\AppData\Roaming\Microsoft\Windows\Recent\CustomDestinations\ae097f1ec3460450.customDestinations-ms'))
Check 'lista skoków Eksploratora i skrót w Recent = ślad Windows' ((Paths $r7c.WindowsTrace) -contains '\Users\Nauczyciel\AppData\Roaming\Microsoft\Windows\Recent\AutomaticDestinations\f01b4d95cf55d32a.automaticDestinations-ms')
foreach ($f in $jlFiles) { Remove-Item -LiteralPath $f }
$r7d = Test-TpResidue -Before $b7 -After (Snap)
Check 'lista skoków usunięta = ZALICZONY' $r7d.Passed
Remove-Item -Recurse -Force "$U\AppData\Roaming\Microsoft\Windows\Recent"

Write-Host '== 8. Raport tekstowy'
$text = Format-TpResult 'próba' $r2
Check 'raport zawiera werdykt i listę błędów' (($text -match 'NIEZALICZONY') -and ($text -match 'BŁĄD – pozostało'))
Save-TpSnapshot $after2 "$Root\migawka.txt"
Check 'zapis migawki do pliku' ((Get-Content "$Root\migawka.txt").Count -eq $after2.Map.Count)

Write-Host ''
Write-Host "Wynik: $script:ok zaliczonych, $script:bad błędów"
Remove-Item -Recurse -Force $Root
if ($script:bad -gt 0) { exit 1 }
exit 0
