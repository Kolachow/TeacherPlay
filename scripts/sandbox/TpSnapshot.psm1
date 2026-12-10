# Migawki systemu plików i rejestru oraz ich porównanie – test „deinstalacja bez śladu”
# (PLAN.md §4.5, §12). Używane przez run-in-sandbox.ps1 (Windows Sandbox) i test-compare.ps1
# (test lokalny na sztucznych katalogach). Windows PowerShell 5.1, bez zależności.
#
# Migawka = słownik (bez rozróżniania wielkości liter) ścieżka → opis:
#   system plików:  "D" katalog, "L" dowiązanie (junction/symlink – bez wchodzenia),
#                   "F|<rozmiar>|<czas modyfikacji>|<SHA-256 albo ->" plik (skrót tylko dla
#                   ścieżek TeacherPlay – reszta systemu to szum, a liczenie trwałoby długo);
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
    public static int AddTree(Dictionary<string, string> map, string root, Regex hash) {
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
                if (d != null) { map[p] = "D"; stack.Push(d); continue; }
                var f = (FileInfo)i;
                long len = 0; long t = 0;
                try { len = f.Length; t = f.LastWriteTimeUtc.Ticks; } catch (Exception) { }
                string sum = (hash != null && hash.IsMatch(p)) ? Sha256(p) : "-";
                map[p] = "F|" + len + "|" + t + "|" + sum;
            }
        }
        return denied;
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

    // Plik .reg (UTF-16 z `reg export`). Zachowuje: klucze i wartości pasujące do `keep`
    // (ścieżka klucza albo nazwa/dane wartości) oraz wszystko pod `fullPrefixes`.
    public static int AddRegFile(Dictionary<string, string> map, string file, Regex keep, string[] fullPrefixes) {
        int n = 0;
        string key = null; bool keyFull = false, keyMatch = false;
        var valueRe = new Regex("^(?:\"((?:[^\"\\\\]|\\\\.)*)\"|(@))=(.*)$");
        string pending = null;
        foreach (var raw in File.ReadLines(file)) {
            string line = raw;
            if (pending != null) { line = pending + line.TrimStart(); pending = null; }
            if (line.EndsWith("\\") && !line.StartsWith("[")) { pending = line.Substring(0, line.Length - 1); continue; }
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

function New-TpSnapshot {
    <#
    .SYNOPSIS Migawka katalogów (`-Roots`) i rejestru (`-RegKeys`, np. HKLM\SOFTWARE, HKCU).
    #>
    param(
        [string[]]$Roots = @(),
        [string[]]$RegKeys = @(),
        [string[]]$RegFiles = @(), # gotowe pliki .reg (test lokalny)
        [string]$WorkDir = $env:TEMP
    )
    $map = [TpSnap.Native]::NewMap()
    $hash = New-Object Text.RegularExpressions.Regex $script:TpPattern
    $denied = 0
    foreach ($r in $Roots) { $denied += [TpSnap.Native]::AddTree($map, $r, $hash) }
    $files = @($RegFiles | Where-Object { $_ })
    foreach ($k in $RegKeys) {
        $f = Join-Path $WorkDir ("tpreg-{0}.reg" -f ([guid]::NewGuid().ToString('N')))
        $p = Start-Process -FilePath "$env:windir\System32\reg.exe" -ArgumentList @('export', "`"$k`"", "`"$f`"", '/y') -Wait -PassThru -WindowStyle Hidden
        if ($p.ExitCode -ne 0) { Write-Warning "reg export ${k}: kod $($p.ExitCode)"; continue }
        $files += $f
    }
    foreach ($f in $files) {
        $null = [TpSnap.Native]::AddRegFile($map, $f, $hash, $script:FullRegPrefixes)
        if ($f -like (Join-Path $WorkDir 'tpreg-*.reg')) { Remove-Item -LiteralPath $f -Force }
    }
    [pscustomobject]@{ Map = $map; Denied = $denied; Taken = Get-Date }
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
    '\\Microsoft\\Windows\\Start Menu\\Programs\\.*\.lnk~', '\\Windows\\Shell\\', '\\Explorer\\Streams\\'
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

Export-ModuleMember -Function New-TpSnapshot, Save-TpSnapshot, Compare-TpSnapshot, Get-TpCategory, Test-TpResidue, Format-TpResult, Get-TpJumpListFiles
