# Migawki systemu plików i rejestru oraz ich porównanie – test „deinstalacja bez śladu”
# (PLAN.md §4.5, §12). Używane przez run-in-sandbox.ps1 (Windows Sandbox) i test-compare.ps1
# (test lokalny na sztucznych katalogach). Windows PowerShell 5.1, bez zależności.
#
# Migawka = słownik (bez rozróżniania wielkości liter) ścieżka → opis:
#   system plików:  "D" katalog, "L" dowiązanie (junction/symlink – bez wchodzenia),
#                   "F|<rozmiar>|<LastWriteTimeUtc w tickach>|<SHA-256 albo ->" plik. Skrót
#                   tylko dla ścieżek pasujących do $TpPattern (kilka plików, wykrywa zmianę
#                   treści przy tym samym rozmiarze i czasie); reszta systemu = ścieżka, rozmiar,
#                   czas – to wystarcza do wykrycia pozostałości. Rozmiar i czas pochodzą
#                   z wyliczania katalogu (FindFirstFile), bez otwierania plików.
#                   Katalogi z $PruneDirs: sam wpis "D", bez zawartości (uzasadnienie niżej).
#   rejestr:        "HKEY_…\klucz" → "K", "HKEY_…\klucz\\:nazwa" → "dane" (z pliku `reg export`;
#                   REG_EXPAND_SZ/REG_MULTI_SZ zdekodowane z hex do tekstu, żeby dało się
#                   je dopasować).

Set-StrictMode -Version Latest

# Wzorzec „ślad TeacherPlay”: nazwa, AppId instalatora (GUID z installer\TeacherPlay.iss),
# AppUserModelID, nazwa programu.
$script:TpPattern = '(?i)teacherplay|87809283-704B-4EC6-9186-2BB2F7D5C21C'
# AppUserModelID programu (installer\TeacherPlay.iss, tp_launcher::shell).
$script:TpAppUserModelId = 'TeacherPlay.TeacherPlay'

if (-not ('TpSnap.Native' -as [type])) {
    Add-Type -Language CSharp -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading.Tasks;

namespace TpSnap {
public static class Native {
    public static Dictionary<string, string> NewMap() {
        return new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
    }

    static string Sha256(string path) {
        try {
            using (var s = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            using (var h = SHA256.Create()) {
                return BitConverter.ToString(h.ComputeHash(s)).Replace("-", "");
            }
        } catch (Exception) { return "nieczytelny"; }
    }

    // Rekurencyjnie, bez wchodzenia w dowiązania; katalogi bez dostępu pomijane (liczone).
    // `prune`: katalogi zapisywane jako "D" bez zawartości (nigdy ścieżki pasujące do `hash`).
    public static int AddTree(Dictionary<string, string> map, string root, Regex hash, Regex prune) {
        int denied = 0;
        var stack = new Stack<DirectoryInfo>();
        var top = new DirectoryInfo(root);
        if (!top.Exists) return 0;
        if (!map.ContainsKey(top.FullName)) map[top.FullName] = "D";
        stack.Push(top);
        while (stack.Count > 0) {
            var dir = stack.Pop();
            List<FileSystemInfo> items;
            try { items = new List<FileSystemInfo>(dir.EnumerateFileSystemInfos()); }
            catch (Exception) { denied++; continue; }
            foreach (var i in items) {
                string p = i.FullName;
                if ((i.Attributes & FileAttributes.ReparsePoint) != 0) { map[p] = "L"; continue; }
                var d = i as DirectoryInfo;
                if (d != null) {
                    map[p] = "D";
                    bool pruned = prune != null && prune.IsMatch(p) && !(hash != null && hash.IsMatch(p));
                    if (!pruned) stack.Push(d);
                    continue;
                }
                var f = (FileInfo)i;
                long len = 0; long t = 0;
                try { len = f.Length; t = f.LastWriteTimeUtc.Ticks; } catch (Exception) { }
                string sum = (hash != null && hash.IsMatch(p)) ? Sha256(p) : "-";
                map[p] = "F|" + len + "|" + t + "|" + sum;
            }
        }
        return denied;
    }

    // Kilka drzew naraz (osobne słowniki, potem scalenie) – w Sandbox odczyt katalogów
    // z obrazu bazowego czeka głównie na wejście/wyjście, więc wątki się nakładają.
    public static int AddTrees(Dictionary<string, string> map, string[] roots, Regex hash, Regex prune) {
        var parts = new Dictionary<string, string>[roots.Length];
        var denied = new int[roots.Length];
        Parallel.For(0, roots.Length, new ParallelOptions { MaxDegreeOfParallelism = 4 }, i => {
            parts[i] = NewMap();
            denied[i] = AddTree(parts[i], roots[i], hash, prune);
        });
        int sum = 0;
        for (int i = 0; i < roots.Length; i++) {
            foreach (var kv in parts[i]) map[kv.Key] = kv.Value;
            sum += denied[i];
        }
        return sum;
    }

    // Pliki .reg równolegle (osobne słowniki, scalenie w kolejności plików).
    public static int AddRegFiles(Dictionary<string, string> map, string[] files, Regex keep, string[] fullPrefixes) {
        var parts = new Dictionary<string, string>[files.Length];
        var counts = new int[files.Length];
        Parallel.For(0, files.Length, new ParallelOptions { MaxDegreeOfParallelism = 4 }, i => {
            parts[i] = NewMap();
            counts[i] = AddRegFile(parts[i], files[i], keep, fullPrefixes);
        });
        int n = 0;
        for (int i = 0; i < files.Length; i++) {
            foreach (var kv in parts[i]) map[kv.Key] = kv.Value;
            n += counts[i];
        }
        return n;
    }

    // Nazwa pliku listy skoków dla AppUserModelID: CRC-64 (odwrócony wielomian
    // 0x92C64265D32139A4, start ~0, bez końcowego XOR) z AppID wielkimi literami w UTF-16LE
    // (jak Assert-JumpListHash w scripts\release-common.ps1).
    public static string AppIdHash(string appId) {
        const ulong Poly = 0x92C64265D32139A4UL;
        ulong crc = ulong.MaxValue;
        foreach (byte b in Encoding.Unicode.GetBytes(appId.ToUpperInvariant())) {
            crc ^= b;
            for (int k = 0; k < 8; k++) crc = (crc & 1UL) != 0 ? (crc >> 1) ^ Poly : crc >> 1;
        }
        return crc.ToString("x16");
    }

    static string Unescape(string s) {
        var b = new StringBuilder();
        for (int i = 0; i < s.Length; i++) {
            if (s[i] == '\\' && i + 1 < s.Length) { i++; }
            b.Append(s[i]);
        }
        return b.ToString();
    }

    static string DecodeHexString(string data) {
        // hex(2):41,00,... / hex(7):... – UTF-16LE; wartości wielotekstowe oddzielone '|'.
        int c = data.IndexOf(':');
        var bytes = new List<byte>();
        foreach (var part in data.Substring(c + 1).Split(',')) {
            var x = part.Trim();
            if (x.Length == 0) continue;
            try { bytes.Add(Convert.ToByte(x, 16)); } catch (Exception) { return data; }
        }
        if (bytes.Count % 2 == 1) bytes.Add(0);
        var s = Encoding.Unicode.GetString(bytes.ToArray()).TrimEnd('\0').Replace('\0', '|');
        return data.Substring(0, c + 1) + "\"" + s + "\"";
    }

    // Czy wartość z klucza spoza `keep`/`fullPrefixes` może pasować: nazwa lub dane tekstowe
    // pasują wprost, a REG_EXPAND_SZ/REG_MULTI_SZ (hex(2)/hex(7)) trzeba najpierw zdekodować.
    // Pozostałe wartości (dword, binarne hex:) pomijamy bez parsowania – w szesnastkowym
    // zapisie i tak nie byłoby tekstu „TeacherPlay”, a to one zajmują większość pliku.
    static bool MayMatch(string line, Regex keep) {
        return keep != null && (keep.IsMatch(line) || line.IndexOf("=hex(2):", StringComparison.Ordinal) >= 0
            || line.IndexOf("=hex(7):", StringComparison.Ordinal) >= 0);
    }

    // Plik .reg (UTF-16 z `reg export`). Zachowuje: klucze i wartości pasujące do `keep`
    // (ścieżka klucza albo nazwa/dane wartości) oraz wszystko pod `fullPrefixes`.
    // Wieloliniowe wartości (kontynuacja „\”) składane w StringBuilder; niepotrzebne są
    // przewijane bez składania (wcześniej sklejanie łańcuchów było kwadratowe – duże
    // wartości binarne w HKLM\SOFTWARE kosztowały minuty).
    public static int AddRegFile(Dictionary<string, string> map, string file, Regex keep, string[] fullPrefixes) {
        int n = 0;
        string key = null; bool keyFull = false, keyMatch = false;
        var valueRe = new Regex("^(?:\"((?:[^\"\\\\]|\\\\.)*)\"|(@))=(.*)$");
        StringBuilder pending = null; bool skipCont = false;
        foreach (var raw in File.ReadLines(file)) {
            string line;
            if (skipCont) { if (!raw.EndsWith("\\")) skipCont = false; continue; }
            if (pending != null) {
                string t = raw.TrimStart();
                if (t.EndsWith("\\")) { pending.Append(t, 0, t.Length - 1); continue; }
                pending.Append(t);
                line = pending.ToString(); pending = null;
            } else {
                line = raw;
                if (line.EndsWith("\\") && !line.StartsWith("[")) {
                    if (key == null || (!keyFull && !keyMatch && !MayMatch(line, keep))) { skipCont = true; continue; }
                    pending = new StringBuilder(line, 0, line.Length - 1, Math.Max(256, line.Length * 4));
                    continue;
                }
            }
            if (line.Length == 0 || line.StartsWith("Windows Registry Editor")) continue;
            if (line.StartsWith("[") && line.EndsWith("]")) {
                key = line.Substring(1, line.Length - 2);
                keyFull = false;
                foreach (var p in fullPrefixes) {
                    if (key.StartsWith(p, StringComparison.OrdinalIgnoreCase)) { keyFull = true; break; }
                }
                keyMatch = keep != null && keep.IsMatch(key);
                if (keyFull || keyMatch) { map[key] = "K"; n++; }
                continue;
            }
            if (key == null) continue;
            if (!keyFull && !keyMatch && !MayMatch(line, keep)) continue;
            var m = valueRe.Match(line);
            if (!m.Success) continue;
            string name = m.Groups[2].Success ? "@" : Unescape(m.Groups[1].Value);
            string data = m.Groups[3].Value;
            if (data.StartsWith("hex(2):") || data.StartsWith("hex(7):")) data = DecodeHexString(data);
            if (keyFull || keyMatch || (keep != null && (keep.IsMatch(name) || keep.IsMatch(data)))) {
                map[key + "\\\\:" + name] = data;
                if (!map.ContainsKey(key)) map[key] = "K";
                n++;
            }
        }
        return n;
    }
}
}
'@
}

# Klucze rejestru zapisywane w całości (nowy wpis o dowolnej nazwie też będzie widoczny).
$script:FullRegPrefixes = @(
    'HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall',
    'HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall',
    'HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall',
    'HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths',
    'HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\App Paths',
    'HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Run',
    'HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run',
    'HKEY_LOCAL_MACHINE\SOFTWARE\RegisteredApplications',
    'HKEY_CURRENT_USER\Software\RegisteredApplications',
    'HKEY_LOCAL_MACHINE\SOFTWARE\Classes\Applications',
    'HKEY_CURRENT_USER\Software\Classes\Applications',
    'HKEY_LOCAL_MACHINE\SOFTWARE\Classes\AppUserModelId',
    'HKEY_CURRENT_USER\Software\Classes\AppUserModelId',
    'HKEY_LOCAL_MACHINE\SOFTWARE\TeacherPlay',
    'HKEY_CURRENT_USER\Software\TeacherPlay'
)

# Katalogi zapisywane bez zawartości (sam wpis "D"): ogromne albo bez przerwy zmieniane przez
# Windows, a ani instalator Inno, ani launcher/program TeacherPlay w nich nie piszą. Wzorce
# dotyczą pełnej ścieżki katalogu. NIE są tu: AppData (poza Packages), menu Start, pulpit,
# ProgramData\TeacherPlay, Program Files\TeacherPlay, TEMP, Recent i listy skoków.
$script:PruneDirs = @(
    # Pakiety Microsoft Store (MSIX). Instalator Inno kopiuje do Program Files\TeacherPlay albo
    # %LOCALAPPDATA%\Programs\TeacherPlay; katalog chroniony ACL TrustedInstaller, tysiące plików.
    '\\Program Files\\WindowsApps$',
    '\\Program Files\\ModifiableWindowsApps$',
    # Microsoft Defender: definicje, historia skanów, kwarantanna – setki MB, zmieniają się same
    # w trakcie testu (szum); żaden składnik TeacherPlay tam nie pisze.
    '\\ProgramData\\Microsoft\\Windows Defender$',
    '\\ProgramData\\Microsoft\\Windows Defender Advanced Threat Protection$',
    # Indeks wyszukiwania Windows (Windows.edb i dzienniki) – baza systemu, zmienia się sama.
    '\\ProgramData\\Microsoft\\Search$',
    # Dane pakietów Store (wspólne i każdego profilu). TeacherPlay nie jest pakietem MSIX, więc
    # nie ma tu katalogu; jedyne, co Windows mógłby tu odłożyć, to pamięć podręczna menu Start
    # (StartMenuExperienceHost) – ślad Windows, którego żaden deinstalator nie usuwa.
    '\\ProgramData\\Packages$',
    '\\Users\\[^\\]+\\AppData\\Local\\Packages$'
)

function New-TpSnapshot {
    <#
    .SYNOPSIS Migawka katalogów (`-Roots`) i rejestru (`-RegKeys`, np. HKLM\SOFTWARE, HKCU).
    Zwraca też czasy części (FsSeconds – katalogi, RegExportSeconds – czekanie na `reg export`
    po katalogach, RegParseSeconds – odczyt plików .reg).
    #>
    param(
        [string[]]$Roots = @(),
        [string[]]$RegKeys = @(),
        [string[]]$RegFiles = @(), # gotowe pliki .reg (test lokalny)
        [string]$WorkDir = $env:TEMP,
        [switch]$NoPrune
    )
    $map = [TpSnap.Native]::NewMap()
    $opt = [Text.RegularExpressions.RegexOptions]::Compiled
    $hash = New-Object Text.RegularExpressions.Regex $script:TpPattern, $opt
    $prune = if ($NoPrune) { $null } else { New-Object Text.RegularExpressions.Regex ('(?i)(' + ($script:PruneDirs -join '|') + ')'), $opt }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    # `reg export` startuje od razu i pracuje równolegle z wyliczaniem katalogów.
    $exports = foreach ($k in $RegKeys) {
        $f = Join-Path $WorkDir ("tpreg-{0}.reg" -f ([guid]::NewGuid().ToString('N')))
        $p = Start-Process -FilePath "$env:windir\System32\reg.exe" -ArgumentList @('export', "`"$k`"", "`"$f`"", '/y') -PassThru -WindowStyle Hidden
        $null = $p.Handle # bez tego ExitCode po WaitForExit() bywa pusty (Windows PowerShell)
        [pscustomobject]@{ Key = $k; File = $f; Process = $p }
    }
    $roots = [string[]]@($Roots | Where-Object { $_ })
    $denied = [TpSnap.Native]::AddTrees($map, $roots, $hash, $prune)
    $fsSec = $sw.Elapsed.TotalSeconds
    $sw.Restart()
    $files = @($RegFiles | Where-Object { $_ })
    foreach ($e in @($exports)) {
        $e.Process.WaitForExit()
        if ($e.Process.ExitCode -ne 0) { Write-Warning "reg export $($e.Key): kod $($e.Process.ExitCode)"; continue }
        $files += $e.File
    }
    $expSec = $sw.Elapsed.TotalSeconds
    $sw.Restart()
    if ($files.Count -gt 0) { $null = [TpSnap.Native]::AddRegFiles($map, [string[]]$files, $hash, [string[]]$script:FullRegPrefixes) }
    foreach ($e in @($exports)) { if (Test-Path -LiteralPath $e.File) { Remove-Item -LiteralPath $e.File -Force } }
    [pscustomobject]@{
        Map = $map; Denied = $denied; Taken = Get-Date
        FsSeconds = $fsSec; RegExportSeconds = $expSec; RegParseSeconds = $sw.Elapsed.TotalSeconds
    }
}

function Save-TpSnapshot([object]$Snapshot, [string]$Path) {
    $lines = foreach ($k in ($Snapshot.Map.Keys | Sort-Object)) { "$k`t$($Snapshot.Map[$k])" }
    [IO.File]::WriteAllLines($Path, [string[]]@($lines), (New-Object Text.UTF8Encoding $true))
}

function Compare-TpSnapshot {
    <#
    .SYNOPSIS Różnice: Added / Removed / Changed (ścieżka, przed, po).
    #>
    param([object]$Before, [object]$After)
    $out = New-Object System.Collections.Generic.List[object]
    foreach ($k in $After.Map.Keys) {
        if (-not $Before.Map.ContainsKey($k)) {
            $out.Add([pscustomobject]@{ Change = 'Added'; Path = $k; Before = $null; After = $After.Map[$k] })
        } elseif ($Before.Map[$k] -ne $After.Map[$k]) {
            $out.Add([pscustomobject]@{ Change = 'Changed'; Path = $k; Before = $Before.Map[$k]; After = $After.Map[$k] })
        }
    }
    foreach ($k in $Before.Map.Keys) {
        if (-not $After.Map.ContainsKey($k)) {
            $out.Add([pscustomobject]@{ Change = 'Removed'; Path = $k; Before = $Before.Map[$k]; After = $null })
        }
    }
    # Elementy pojedynczo (wywołujący zbiera je przez @(...)).
    $out | Sort-Object Path
}

# Ślady samego Windows (nie tworzy ich program ani instalator i żaden deinstalator ich nie
# usuwa): rejestr powłoki, zgodności i telemetrii, pamięci podręczne Eksploratora.
$script:WindowsTraces = @(
    '\\AppCompatFlags\\', '\\MuiCache', '\\UserAssist\\', '\\FeatureUsage\\', '\\bam\\',
    '\\UFH\\SHC', '\\RecentDocs', '\\ComDlg32\\', '\\Explorer\\StartPage', '\\CloudStore\\',
    '\\Shell\\Bags', '\\Shell\\BagMRU', '\\Notifications\\', '\\TaskBand', '\\AppCompatCache',
    '\\Microsoft\\Windows\\Recent\\', '\\Explorer\\iconcache', '\\Explorer\\thumbcache',
    '\\Microsoft\\Windows\\Caches\\', '\\Windows\\CurrentVersion\\Search\\',
    '\\Microsoft\\Windows\\Start Menu\\Programs\\.*\.lnk~', '\\Windows\\Shell\\', '\\Explorer\\Streams\\',
    # Menu Start i dźwięk (test 10.12.2026): pamięć kafelka AppUserModelID i zapamiętane
    # urządzenie audio programu – zapisuje je powłoka i usługa audio Windows, nie instalator.
    '\\CurrentVersion\\Start\\TileProperties\\', '\\CurrentVersion\\AppListBackup\\', '\\Audio\\PolicyConfig\\PropertyStore\\'
)

# Wyjątki dozwolone zawsze (PLAN.md §4.5, notatki Fazy 6–7): log deinstalacji w %TEMP%
# (`UninstallLogging=yes`, przy deinstalacji z „Programy i funkcje”).
$script:AllowedAlways = @(
    '\\Temp\\Uninstall Log[^\\]*\.txt$'
)

# Lista skoków TeacherPlay (P2-D1): Recent\AutomaticDestinations\<skrót>.automaticDestinations-ms
# i CustomDestinations\<skrót>.customDestinations-ms. Deinstalator ją usuwa, więc pozostałość
# to błąd – sprawdzane przed regułą „ślad Windows” dla \Microsoft\Windows\Recent\.
$script:TpJumpListHash = [TpSnap.Native]::AppIdHash($script:TpAppUserModelId)
$script:TpJumpListPattern = '(?i)\\Microsoft\\Windows\\Recent\\(AutomaticDestinations\\' + $script:TpJumpListHash +
    '\.automaticDestinations-ms|CustomDestinations\\' + $script:TpJumpListHash + '\.customDestinations-ms)$'

function Get-TpJumpListFiles {
    <#
    .SYNOPSIS Ścieżki plików listy skoków TeacherPlay w katalogu Roaming profilu.
    #>
    param([Parameter(Mandatory)] [string]$Roaming)
    @(
        (Join-Path $Roaming "Microsoft\Windows\Recent\AutomaticDestinations\$($script:TpJumpListHash).automaticDestinations-ms"),
        (Join-Path $Roaming "Microsoft\Windows\Recent\CustomDestinations\$($script:TpJumpListHash).customDestinations-ms")
    )
}

function Get-TpCategory {
    <#
    .SYNOPSIS Kategoria różnicy: Expected (oczekiwana pozostałość wariantu), Allowed
    (wyjątek z planu), WindowsTrace (ślad systemu), Fail (TeacherPlay – błąd), Noise (inne).
    #>
    param([object]$Diff, [string[]]$Expected = @(), [string[]]$Allowed = @())
    $p = $Diff.Path
    $text = "$p $($Diff.Before) $($Diff.After)"
    foreach ($re in $Expected) { if ($p -match $re) { return 'Expected' } }
    foreach ($re in ($script:AllowedAlways + $Allowed)) { if ($p -match $re) { return 'Allowed' } }
    if ($p -match $script:TpJumpListPattern) { return 'Fail' }
    foreach ($re in $script:WindowsTraces) { if ($p -match $re) { return 'WindowsTrace' } }
    if ($text -match $script:TpPattern) { return 'Fail' }
    'Noise'
}

function Test-TpResidue {
    <#
    .SYNOPSIS Ocena wariantu: różnice „przed instalacją” → „po deinstalacji”, kategorie,
    sprawdzenie, że oczekiwane pozostałości rzeczywiście są (`-MustRemain`).
    #>
    param(
        [object]$Before, [object]$After,
        [string[]]$Expected = @(), [string[]]$MustRemain = @(), [string[]]$Allowed = @()
    )
    $diffs = @(Compare-TpSnapshot $Before $After)
    $rows = foreach ($d in $diffs) {
        $d | Add-Member -NotePropertyName Category -NotePropertyValue (Get-TpCategory $d $Expected $Allowed) -PassThru
    }
    $rows = @($rows)
    $missing = @()
    foreach ($re in $MustRemain) {
        $hit = @($After.Map.Keys | Where-Object { $_ -match $re })
        if ($hit.Count -eq 0) { $missing += $re }
    }
    $fail = @($rows | Where-Object { $_.Category -eq 'Fail' })
    [pscustomobject]@{
        Passed = ($fail.Count -eq 0 -and $missing.Count -eq 0)
        Fail = $fail
        Expected = @($rows | Where-Object { $_.Category -eq 'Expected' })
        Allowed = @($rows | Where-Object { $_.Category -eq 'Allowed' })
        WindowsTrace = @($rows | Where-Object { $_.Category -eq 'WindowsTrace' })
        Noise = @($rows | Where-Object { $_.Category -eq 'Noise' })
        MissingExpected = $missing
    }
}

function Format-TpResult {
    param([string]$Title, [object]$Result, [int]$NoiseLimit = 150)
    $sb = New-Object Text.StringBuilder
    $verdict = if ($Result.Passed) { 'ZALICZONY' } else { 'NIEZALICZONY' }
    [void]$sb.AppendLine("=== $Title – $verdict")
    [void]$sb.AppendLine(("    błędy (ślady TeacherPlay): {0}; oczekiwane pozostałości: {1}; dozwolone: {2}; ślady Windows: {3}; inne zmiany systemu: {4}" -f `
                $Result.Fail.Count, $Result.Expected.Count, $Result.Allowed.Count, $Result.WindowsTrace.Count, $Result.Noise.Count))
    foreach ($m in $Result.MissingExpected) { [void]$sb.AppendLine("    BRAK oczekiwanej pozostałości: $m") }
    $sections = @(
        @('BŁĄD – pozostało / zmieniło się', $Result.Fail, 100000),
        @('oczekiwane (wariant)', $Result.Expected, 400),
        @('dozwolone', $Result.Allowed, 400),
        @('ślady Windows (informacyjnie)', $Result.WindowsTrace, 200),
        @('inne zmiany systemu (szum, informacyjnie)', $Result.Noise, $NoiseLimit)
    )
    foreach ($s in $sections) {
        $list = @($s[1])
        if ($list.Count -eq 0) { continue }
        [void]$sb.AppendLine("  -- $($s[0]):")
        foreach ($d in ($list | Select-Object -First $s[2])) {
            $detail = switch ($d.Change) { 'Added' { $d.After } 'Removed' { $d.Before } default { "$($d.Before) -> $($d.After)" } }
            [void]$sb.AppendLine("     [$($d.Change)] $($d.Path)   $detail")
        }
        if ($list.Count -gt $s[2]) { [void]$sb.AppendLine("     … i $($list.Count - $s[2]) więcej") }
    }
    $sb.ToString()
}

function Format-TpSnapshotTiming([string]$Name, [object]$Snapshot, [double]$TotalSeconds) {
    '   [{0:HH:mm:ss}] migawka „{1}”: {2:N0} s (katalogi {3:N0} s, reg export – czekanie {4:N0} s, rejestr {5:N0} s), {6} wpisów, {7} katalogów bez dostępu' -f `
        $Snapshot.Taken, $Name, $TotalSeconds, $Snapshot.FsSeconds, $Snapshot.RegExportSeconds, $Snapshot.RegParseSeconds, $Snapshot.Map.Count, $Snapshot.Denied
}

Export-ModuleMember -Function New-TpSnapshot, Save-TpSnapshot, Compare-TpSnapshot, Get-TpCategory, Test-TpResidue, Format-TpResult, Get-TpJumpListFiles, Format-TpSnapshotTiming
