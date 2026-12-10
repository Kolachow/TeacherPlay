<#
.SYNOPSIS
    Publikuje podpisane wydanie TeacherPlay na GitHub (Kolachow/TeacherPlay). Uruchamia autor.

.DESCRIPTION
    Trzeci krok wydania (PLAN.md §4.6): build-release.ps1 -> sign.ps1 -> publish.ps1.

    Najpierw kontrole (żadna nie zmienia niczego na GitHub):
      - wersja X.Y.Z = Cargo.toml = build-info.json = ProductVersion obu exe i instalatora;
      - TeacherPlay-X.Y.Z-setup.exe, teacherplay-app.exe w zip i oba exe w bin\ podpisane
        (ważny podpis, SHA-256, znacznik czasu, ten sam certyfikat, Subject DN z
        scripts\release-signing.json);
      - archiwum zgodne z limitami tp-update (płaskie, <= 16 plików, Stored/Deflate, rozmiary);
      - znacznik vX.Y.Z nie istnieje ani lokalnie, ani na GitHub; gh zalogowany;
      - wersja wyższa niż obecne releases/latest (albo -NotLatest dla poprawki starszej
        linii; D3 w docs\review-faza7.md).

    Potem:
      1. SHA256SUMS (format sha256sum: "<sha256>  <nazwa>", LF) dla instalatora i zip;
      2. gh release create vX.Y.Z --draft (szkic, bez plików);
      3. gh release upload: instalator, zip, SHA256SUMS; kontrola rozmiarów na GitHub;
      4. gh release edit --draft=false --prerelease=false --latest (dopiero teraz widoczne
         dla programu przez releases/latest); z -NotLatest: --latest=false.
    Przy błędzie po kroku 2 szkic zostaje na GitHub (niewidoczny dla użytkowników) - skrypt
    wypisuje, jak go dokończyć albo usunąć.

.PARAMETER Version
    Wersja wydania X.Y.Z (znacznik vX.Y.Z), zgodna z Cargo.toml.

.PARAMETER OutRoot
    Katalog wydań na dysku D. Domyślnie D:\DevCache\release.

.PARAMETER NotesFile
    Plik z opisem wydania (Markdown). Domyślnie krótki opis z wersją.

.PARAMETER Repo
    Repozytorium GitHub. Domyślnie Kolachow/TeacherPlay.

.PARAMETER SignTool
    Ścieżka do signtool.exe (do signtool verify /pa). Domyślnie najnowszy z Windows SDK.

.PARAMETER NotLatest
    Poprawka starszej linii (np. 1.0.1, gdy istnieje 1.1.0): wydanie nie zostaje "latest",
    więc tp-update i instalator jej nie zaproponują. Bez tego przełącznika wersja niższa
    niż obecne latest przerywa publikację.

.PARAMETER DryRun
    Wykonuje kontrole i tylko wypisuje SHA256SUMS i polecenia gh. Niczego nie zapisuje ani nie publikuje.

.EXAMPLE
    .\scripts\publish.ps1 -Version 1.0.0 -DryRun

.EXAMPLE
    .\scripts\publish.ps1 -Version 1.0.0 -NotesFile D:\DevCache\release\notes-1.0.0.md
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$Version,
    [string]$OutRoot = 'D:\DevCache\release',
    [string]$NotesFile,
    [string]$Repo = 'Kolachow/TeacherPlay',
    [string]$SignTool,
    [switch]$NotLatest,
    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'release-common.ps1')

$problems = New-Object System.Collections.Generic.List[string]
# W trybie próbnym błąd kontroli jest zapisywany i skrypt idzie dalej, żeby pokazać wszystko.
function Add-Problem([string]$Text) {
    if (-not $DryRun) { Stop-Release $Text }
    $problems.Add($Text)
    Write-Host "    BŁĄD: $Text" -ForegroundColor Red
}
function Test-Step([scriptblock]$Block) {
    try { & $Block } catch { Add-Problem ($_.Exception.Message -replace '^BŁĄD: ', '') }
}
function Format-Cmd([string[]]$a) {
    ($a | ForEach-Object { if ($_ -match '[\s"]') { '"' + ($_ -replace '"', '\"') + '"' } else { $_ } }) -join ' '
}

$tag = "v$Version"
try {
    if ($DryRun) { Write-Host 'TRYB PRÓBNY: nic nie zostanie zapisane ani wysłane na GitHub.' -ForegroundColor Yellow }
    Write-Step 'Środowisko i wersja'
    Initialize-ReleaseEnv
    $signToolPath = Find-SignTool $SignTool
    Assert-ReleaseVersion $Version
    $relDir = Get-ReleaseDir $OutRoot $Version
    $bin = Join-Path $relDir 'bin'
    $app = Join-Path $bin $script:AppExe
    $launcher = Join-Path $bin $script:LauncherExe
    $zipName = Get-ZipName $Version
    $setupName = Get-InstallerName $Version
    $zip = Join-Path $relDir $zipName
    $setup = Join-Path $relDir $setupName
    foreach ($f in @($app, $launcher, $zip, $setup)) {
        if (-not (Test-Path -LiteralPath $f)) { Stop-Release "brak $f. Najpierw build-release.ps1 i sign.ps1." }
    }
    $infoPath = Join-Path $relDir 'build-info.json'
    $info = $null
    if (Test-Path -LiteralPath $infoPath) { $info = Get-Content -LiteralPath $infoPath -Raw -Encoding UTF8 | ConvertFrom-Json }
    Test-Step {
        if (-not $info) { Stop-Release 'brak build-info.json' }
        if ($info.version -ne $Version) { Stop-Release "build-info.json opisuje wersję $($info.version)" }
        if (-not $info.signed) { Stop-Release 'build-info.json: wydanie nie przeszło sign.ps1' }
        if ($info.PSObject.Properties['dirty'] -and $info.dirty) {
            Stop-Release 'build-info.json: wydanie zbudowano z niezatwierdzonymi zmianami - zrób commit i zbuduj ponownie (build-release.ps1 -Force), potem sign.ps1'
        }
        Write-Ok 'build-info.json zgodny'
    }
    Test-Step { Assert-ProductVersion $app $Version }
    Test-Step { Assert-ProductVersion $launcher $Version }
    Test-Step { Assert-GuiSubsystem $app }
    Test-Step { Assert-GuiSubsystem $launcher }
    Test-Step { Assert-ProductVersion $setup $Version }

    Write-Step 'Archiwum aplikacji'
    $tmpCheck = Join-Path $env:TEMP "tp-publish-$PID"
    Test-Step {
        $entries = Test-AppZip $zip
        Write-Ok "$zipName`: $($entries -join ', ')"
        # exe w zip musi być tym samym (podpisanym) plikiem co bin\teacherplay-app.exe
        New-Item -ItemType Directory -Force $tmpCheck | Out-Null
        $za = [IO.Compression.ZipFile]::OpenRead($zip)
        try {
            $e = $za.GetEntry($script:AppExe)
            [IO.Compression.ZipFileExtensions]::ExtractToFile($e, (Join-Path $tmpCheck $script:AppExe), $true)
        } finally { $za.Dispose() }
        if ((Get-Sha256 (Join-Path $tmpCheck $script:AppExe)) -ne (Get-Sha256 $app)) {
            Stop-Release "$($script:AppExe) w zip różni się od bin\$($script:AppExe) (zip sprzed podpisu?)"
        }
        Write-Ok 'exe w zip = bin\teacherplay-app.exe'
    }

    Write-Step 'Podpisy (signtool verify /pa, SHA-256, znacznik czasu, Subject DN)'
    $cfg = Read-SigningConfig
    $thumbs = @{}
    $toCheck = @($app, $launcher, $setup)
    $zipExe = Join-Path $tmpCheck $script:AppExe
    if (Test-Path -LiteralPath $zipExe) { $toCheck += $zipExe }
    foreach ($f in $toCheck) {
        Test-Step {
            $s = Get-SignatureState $f $signToolPath
            $n = Split-Path $f -Leaf
            if ($f -eq $zipExe) { $n = "$n (w zip)" }
            if ($s.Problems) { Stop-Release "${n}: $($s.Problems -join '; ')" }
            if ($cfg.subject -and $s.Subject -cne $cfg.subject) { Stop-Release "${n}: Subject DN '$($s.Subject)' różni się od release-signing.json" }
            $thumbs[$s.Thumbprint] = $true
            Write-Ok "${n}: podpisany ($($s.Thumbprint))"
        }
    }
    Test-Step {
        if ($thumbs.Count -gt 1) { Stop-Release 'pliki podpisane różnymi certyfikatami' }
        if (-not $cfg.subject) { Stop-Release 'pusty subject w scripts\release-signing.json (uruchom sign.ps1)' }
    }
    if (Test-Path -LiteralPath $tmpCheck) { Remove-Item -LiteralPath $tmpCheck -Recurse -Force }

    Write-Step 'GitHub i znacznik'
    $gh = Get-Command gh -ErrorAction SilentlyContinue
    $git = Get-Command git -ErrorAction SilentlyContinue
    $commit = Get-GitCommit
    Test-Step {
        if (-not $commit) { Stop-Release 'repozytorium nie ma commitów - nie ma czego oznaczyć znacznikiem' }
        if ($info -and $info.commit -and $info.commit -ne $commit) {
            # Dozwolone: po buildzie zatwierdzono tylko scripts/release-signing.json (pierwszy podpis).
            $diff = @(Invoke-Native $git.Source @('-C', $script:RepoRoot, 'diff', '--name-only', $info.commit, $commit) -Capture -AllowFail | Where-Object { $_ })
            if ($LASTEXITCODE -ne 0 -or ($diff | Where-Object { $_ -ne 'scripts/release-signing.json' })) {
                Stop-Release "HEAD ($commit) różni się od commitu builda ($($info.commit)) nie tylko w scripts/release-signing.json - zbuduj wydanie ponownie"
            }
        }
        if (Test-GitDirty) { Stop-Release 'niezatwierdzone zmiany w repozytorium' }
        Write-Ok "commit $commit"
    }
    Test-Step {
        if ($git) {
            $local = Invoke-Native $git.Source @('-C', $script:RepoRoot, 'tag', '--list', $tag) -Capture -AllowFail
            if ($local | Where-Object { $_.Trim() -eq $tag }) { Stop-Release "znacznik $tag istnieje lokalnie" }
        }
        Write-Ok "brak lokalnego znacznika $tag"
    }
    Test-Step {
        if (-not $gh) { Stop-Release 'brak gh (GitHub CLI)' }
        Invoke-Native $gh.Source @('auth', 'status', '--hostname', 'github.com') -Capture -AllowFail | Out-Null
        if ($LASTEXITCODE -ne 0) { Stop-Release 'gh nie jest zalogowany - uruchom: gh auth login' }
        Write-Ok 'gh zalogowany'
        # GET bez zmian: 404 = znacznik i wydanie nie istnieją
        $r = Invoke-Native $gh.Source @('api', "repos/$Repo/git/ref/tags/$tag") -Capture -AllowFail
        if ($LASTEXITCODE -eq 0) { Stop-Release "znacznik $tag już istnieje na GitHub" }
        if (-not ($r -match 'HTTP 404|Not Found')) { Stop-Release "nie udało się sprawdzić znacznika na GitHub: $($r -join ' ')" }
        $r = Invoke-Native $gh.Source @('api', "repos/$Repo/releases/tags/$tag") -Capture -AllowFail
        if ($LASTEXITCODE -eq 0) { Stop-Release "wydanie $tag już istnieje na GitHub" }
        Write-Ok "brak znacznika i wydania $tag na GitHub"
    }
    $latestFlag = $null
    Test-Step {
        if (-not $gh) { Stop-Release 'brak gh (GitHub CLI) - nie można sprawdzić releases/latest' }
        $latestTag = Get-LatestReleaseTag $gh.Source $Repo
        $decision = Resolve-LatestFlag $Version $latestTag $NotLatest.IsPresent
        if ($decision.Problem) { Stop-Release $decision.Problem }
        $script:latestFlag = $decision.Flag
        $shown = $latestTag; if (-not $shown) { $shown = 'brak wydań' }
        Write-Ok "obecne latest: $shown; publikacja z $($decision.Flag)"
    }

    Write-Step 'SHA256SUMS'
    $sumsText = (@($setupName, $zipName) | ForEach-Object { "$(Get-Sha256 (Join-Path $relDir $_))  $_" }) -join "`n"
    $sumsText += "`n"
    $sums = Join-Path $relDir 'SHA256SUMS'
    Write-Host ($sumsText.TrimEnd() -split "`n" | ForEach-Object { "    $_" } | Out-String).TrimEnd()

    $notesArgs = @('--notes', "TeacherPlay $Version")
    if ($NotesFile) {
        if (-not (Test-Path -LiteralPath $NotesFile)) { Stop-Release "brak pliku $NotesFile" }
        $notesArgs = @('--notes-file', $NotesFile)
    }
    $target = $commit
    if (-not $target) { $target = '<commit>' }
    $cmdCreate  = @('release', 'create', $tag, '--repo', $Repo, '--draft', '--title', "TeacherPlay $Version", '--target', $target) + $notesArgs
    $cmdUpload  = @('release', 'upload', $tag, '--repo', $Repo, $setup, $zip, $sums)
    $flag = $latestFlag
    if (-not $flag) { $flag = '--latest' }   # tylko w trybie próbnym z problemem powyżej
    $cmdPublish = @('release', 'edit', $tag, '--repo', $Repo, '--draft=false', '--prerelease=false', $flag)

    if ($DryRun) {
        Write-Step 'Polecenia, które zostałyby wykonane'
        Write-Host "    zapis $sums (ASCII, LF)"
        foreach ($c in @($cmdCreate, $cmdUpload, $cmdPublish)) { Write-Host "    gh $(Format-Cmd $c)" }
        Write-Host "    gh release view $tag --repo $Repo --json isDraft,isPrerelease,assets   (kontrola)"
        Write-Host ''
        if ($problems.Count) {
            Write-Host "PRÓBA: $($problems.Count) problem(ów) - publikacja zostałaby przerwana:" -ForegroundColor Red
            $problems | ForEach-Object { Write-Host "  - $_" -ForegroundColor Red }
            exit 1
        }
        Write-Host 'PRÓBA: wszystkie kontrole przeszły. Uruchom bez -DryRun, żeby opublikować.' -ForegroundColor Green
        exit 0
    }

    $tmpSums = "$sums.tmp-$PID"
    [IO.File]::WriteAllText($tmpSums, $sumsText, (New-Object Text.ASCIIEncoding))
    Move-Atomic $tmpSums $sums
    Write-Ok 'SHA256SUMS zapisany'

    Write-Step "Szkic wydania $tag"
    Invoke-Native $gh.Source $cmdCreate
    try {
        Write-Step 'Wysyłanie plików'
        Invoke-Native $gh.Source $cmdUpload
        $view = (Invoke-Native $gh.Source @('release', 'view', $tag, '--repo', $Repo, '--json', 'isDraft,assets') -Capture) -join "`n" | ConvertFrom-Json
        foreach ($f in @($setup, $zip, $sums)) {
            $n = Split-Path $f -Leaf
            $a = @($view.assets | Where-Object { $_.name -eq $n })
            if ($a.Count -ne 1) { Stop-Release "na GitHub brak pliku $n" }
            if ([int64]$a[0].size -ne (Get-Item -LiteralPath $f).Length) { Stop-Release "na GitHub $n ma inny rozmiar" }
        }
        Write-Ok 'pliki na GitHub zgodne (nazwy i rozmiary)'

        Write-Step 'Publikacja (bez pre-release)'
        Invoke-Native $gh.Source $cmdPublish
        $view = (Invoke-Native $gh.Source @('release', 'view', $tag, '--repo', $Repo, '--json', 'isDraft,isPrerelease,url') -Capture) -join "`n" | ConvertFrom-Json
        if ($view.isDraft -or $view.isPrerelease) { Stop-Release "wydanie ma isDraft=$($view.isDraft), isPrerelease=$($view.isPrerelease)" }
    } catch {
        Write-Host ''
        Write-Host "Szkic $tag zostaje na GitHub (niewidoczny dla programu). Dokończ ręcznie albo usuń:" -ForegroundColor Yellow
        Write-Host "  gh release view $tag --repo $Repo --web"
        Write-Host "  gh release delete $tag --repo $Repo   (szkic nie tworzy jeszcze znacznika)"
        throw
    }

    Write-Host ''
    Write-Host "GOTOWE: opublikowano $tag - $($view.url)" -ForegroundColor Green
    exit 0
} catch {
    Write-Host ''
    Write-Host "$($_.Exception.Message)" -ForegroundColor Red
    Write-Host 'Publikacja PRZERWANA.' -ForegroundColor Red
    exit 1
}
