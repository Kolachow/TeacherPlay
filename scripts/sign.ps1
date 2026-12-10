<#
.SYNOPSIS
    Podpisuje wydanie TeacherPlay certyfikatem Certum Open Source (SimplySign). Uruchamia autor.

.DESCRIPTION
    Drugi krok wydania (PLAN.md §4.6): build-release.ps1 -> sign.ps1 -> publish.ps1.

    Kolejno:
      1. sprawdza, czy certyfikat do podpisu kodu jest w magazynie Windows (CurrentUser\My);
         jeśli nie, prosi o zalogowanie w SimplySign Desktop i czeka;
      2. podpisuje bin\teacherplay-app.exe, potem bin\TeacherPlay.exe:
         signtool sign /fd sha256 /tr http://time.certum.pl /td sha256 /sha1 <odcisk>;
      3. przebudowuje teacherplay-app-X.Y.Z.zip i instalator (ISCC) z podpisanych exe;
      4. podpisuje instalator;
      5. sprawdza wszystko: signtool verify /pa, SHA-256, znacznik czasu, ten sam certyfikat,
         Subject DN taki sam jak w poprzednim wydaniu, ProductVersion = X.Y.Z.

    Każdy plik jest podpisywany na kopii i dopiero po sprawdzeniu podmieniany atomowo.
    Pliki już poprawnie podpisane tym samym certyfikatem są pomijane (można ponowić po przerwie).

    Subject DN poprzedniego wydania: parametr -ExpectedSubject albo pole "subject" w
    scripts\release-signing.json. Przy pierwszym podpisie (puste pole) skrypt zapisuje tam
    odcisk i Subject DN - zatwierdź ten plik w repozytorium.

.PARAMETER Version
    Wersja wydania X.Y.Z, zgodna z Cargo.toml i katalogiem z build-release.ps1.

.PARAMETER Thumbprint
    Odcisk SHA-1 certyfikatu. Domyślnie z release-signing.json, a gdy pusty - jedyny ważny
    certyfikat Certum do podpisu kodu w CurrentUser\My.

.PARAMETER ExpectedSubject
    Subject DN, który musi mieć certyfikat (zastępuje wartość z release-signing.json).

.PARAMETER OutRoot
    Katalog wydań na dysku D. Domyślnie D:\DevCache\release.

.PARAMETER SignTool
    Ścieżka do signtool.exe. Domyślnie najnowszy z Windows SDK.

.PARAMETER Iscc
    Ścieżka do ISCC.exe. Domyślnie D:\DevTools\InnoSetup6\ISCC.exe.

.PARAMETER DryRun
    Tylko sprawdza pliki i certyfikat i wypisuje, co zostałoby zrobione. Niczego nie podpisuje.

.EXAMPLE
    .\scripts\sign.ps1 -Version 1.0.0 -DryRun

.EXAMPLE
    .\scripts\sign.ps1 -Version 1.0.0
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$Version,
    [string]$Thumbprint,
    [string]$ExpectedSubject,
    [string]$OutRoot = 'D:\DevCache\release',
    [string]$SignTool,
    [string]$Iscc,
    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'release-common.ps1')

$CodeSigningOid = '1.3.6.1.5.5.7.3.3'

function Find-SigningCert([string]$Thumb) {
    $now = Get-Date
    $certs = @(Get-ChildItem Cert:\CurrentUser\My | Where-Object {
        $_.NotAfter -gt $now -and $_.NotBefore -le $now -and
        ($_.EnhancedKeyUsageList | Where-Object { $_.ObjectId -eq $CodeSigningOid })
    })
    if ($Thumb) {
        $t = ($Thumb -replace '\s', '').ToUpperInvariant()
        return @($certs | Where-Object { $_.Thumbprint -eq $t })
    }
    return @($certs | Where-Object { $_.Issuer -match 'Certum' })
}

# Podpisuje kopię pliku, sprawdza ją i podmienia oryginał atomowo.
function Invoke-SignFile([string]$Path, [string]$Thumb) {
    $name = Split-Path $Path -Leaf
    $cur = Get-SignatureState $Path $script:SignToolPath
    if ($cur.Thumbprint -eq $Thumb -and -not $cur.Problems) {
        Write-Ok "$name już podpisany tym certyfikatem - pomijam"
        return
    }
    if ($DryRun) {
        if (-not $Thumb) { $Thumb = '<odcisk>' }
        Write-Host "    [próba] signtool sign /fd sha256 /tr $($script:TimestampUrl) /td sha256 /sha1 $Thumb `"$Path`""
        return
    }
    $tmp = Join-Path (Split-Path $Path -Parent) ("signing-$PID-" + $name)
    Copy-Item -LiteralPath $Path -Destination $tmp -Force
    try {
        $ok = $false
        for ($i = 1; $i -le 3 -and -not $ok; $i++) {
            Invoke-Native $script:SignToolPath @('sign', '/fd', 'sha256', '/tr', $script:TimestampUrl, '/td', 'sha256', '/sha1', $Thumb, $tmp) -AllowFail
            if ($LASTEXITCODE -eq 0) { $ok = $true }
            elseif ($i -lt 3) { Write-Warn2 "signtool nie podpisał $name (próba $i/3; serwer znacznika czasu albo SimplySign). Ponawiam za 10 s."; Start-Sleep -Seconds 10 }
        }
        if (-not $ok) { Stop-Release "nie udało się podpisać $name. Sprawdź logowanie w SimplySign Desktop i połączenie z $($script:TimestampUrl)." }
        $st = Get-SignatureState $tmp $script:SignToolPath
        if ($st.Problems) { Stop-Release "$name po podpisie: $($st.Problems -join '; ')" }
        if ($st.Thumbprint -ne $Thumb) { Stop-Release "$name podpisany innym certyfikatem ($($st.Thumbprint))" }
        $fs = [IO.File]::Open($tmp, 'Open', 'ReadWrite', 'None'); try { $fs.Flush($true) } finally { $fs.Dispose() }
        Move-Atomic $tmp $Path
        Write-Ok "$name podpisany"
    } finally {
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force }
    }
}

try {
    Write-Step 'Środowisko'
    Initialize-ReleaseEnv
    $script:SignToolPath = Find-SignTool $SignTool
    Write-Ok "signtool: $($script:SignToolPath)"
    $Iscc = Find-Iscc $Iscc
    Assert-ReleaseVersion $Version
    $relDir = Get-ReleaseDir $OutRoot $Version
    $bin = Join-Path $relDir 'bin'
    $app = Join-Path $bin $script:AppExe
    $launcher = Join-Path $bin $script:LauncherExe
    $zip = Join-Path $relDir (Get-ZipName $Version)
    $setup = Join-Path $relDir (Get-InstallerName $Version)
    $infoPath = Join-Path $relDir 'build-info.json'
    foreach ($f in @($app, $launcher, $infoPath)) {
        if (-not (Test-Path -LiteralPath $f)) { Stop-Release "brak $f. Najpierw: .\scripts\build-release.ps1 -Version $Version" }
    }
    $info = Get-Content -LiteralPath $infoPath -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($info.version -ne $Version) { Stop-Release "build-info.json opisuje wersję $($info.version), nie $Version" }
    if ($info.PSObject.Properties['dirty'] -and $info.dirty) {
        $msg = 'wydanie zbudowano z niezatwierdzonymi zmianami (build-info.json: dirty) - publish.ps1 go odrzuci. Zrób commit i: .\scripts\build-release.ps1 -Version ' + $Version + ' -Force'
        if ($DryRun) { Write-Warn2 $msg } else { Stop-Release $msg }
    }
    Assert-ProductVersion $app $Version
    Assert-ProductVersion $launcher $Version
    Assert-GuiSubsystem $app
    Assert-GuiSubsystem $launcher

    # Niepodpisane exe muszą być tymi z build-release.ps1 (nikt ich nie podmienił).
    foreach ($f in @($app, $launcher)) {
        $rel = 'bin\' + (Split-Path $f -Leaf)
        $st = Get-AuthenticodeSignature -LiteralPath $f
        if ($st.Status -eq 'NotSigned') {
            $exp = $info.files.$rel.sha256
            if ((Get-Sha256 $f) -ne $exp) { Stop-Release "$rel różni się od pliku z build-release.ps1 (SHA-256). Zbuduj wydanie ponownie." }
        }
    }
    # Licencje (licenses\) wchodzą do przebudowanego archiwum i instalatora – te same co w buildzie.
    foreach ($name in $script:LicenseFiles.Keys) {
        $rel = 'licenses\' + $name
        $f = Join-Path $relDir $rel
        $exp = $info.files.$rel
        if (-not $exp -or -not (Test-Path -LiteralPath $f) -or (Get-Sha256 $f) -ne $exp.sha256) {
            Stop-Release "$rel brak albo różni się od pliku z build-release.ps1. Zbuduj wydanie ponownie."
        }
    }
    Write-Ok 'pliki z build-release.ps1 nienaruszone'

    Write-Step 'Certyfikat (SimplySign Desktop)'
    $cfg = Read-SigningConfig
    if (-not $Thumbprint) { $Thumbprint = $cfg.thumbprint }
    if (-not $ExpectedSubject) { $ExpectedSubject = $cfg.subject }
    $cert = $null
    while (-not $cert) {
        $found = @(Find-SigningCert $Thumbprint)
        if ($found.Count -eq 1) { $cert = $found[0]; break }
        if ($found.Count -gt 1) {
            $found | ForEach-Object { Write-Host "    $($_.Thumbprint)  $($_.Subject)  (do $($_.NotAfter.ToString('yyyy-MM-dd')))" }
            Stop-Release 'w magazynie jest kilka pasujących certyfikatów - wskaż jeden parametrem -Thumbprint'
        }
        $what = 'certyfikatu Certum do podpisu kodu'
        if ($Thumbprint) { $what = "certyfikatu o odcisku $Thumbprint" }
        if ($DryRun) { Write-Warn2 "brak $what w CurrentUser\My (zaloguj się w SimplySign Desktop przed właściwym podpisem)"; break }
        Write-Host "    Brak $what w magazynie Windows." -ForegroundColor Yellow
        Write-Host '    Uruchom SimplySign Desktop, zaloguj się (kod z aplikacji SimplySign na telefonie)'
        $ans = Read-Host '    i naciśnij Enter, żeby sprawdzić ponownie (albo wpisz q, żeby przerwać)'
        if ($ans -eq 'q') { Stop-Release 'przerwano - certyfikat niedostępny' }
    }
    if ($cert) {
        Write-Ok "certyfikat $($cert.Thumbprint), ważny do $($cert.NotAfter.ToString('yyyy-MM-dd'))"
        Write-Host "    Subject DN: $($cert.Subject)"
        if ($cert.NotAfter -lt (Get-Date).AddDays(30)) { Write-Warn2 'certyfikat wygasa w ciągu 30 dni - zamów odnowienie z TYM SAMYM Subject DN' }
        if ($ExpectedSubject) {
            if ($cert.Subject -cne $ExpectedSubject) {
                Stop-Release "Subject DN certyfikatu różni się od poprzedniego wydania.`n  jest:      $($cert.Subject)`n  oczekiwano: $ExpectedSubject`nZainstalowane kopie odrzuciłyby taką aktualizację (tp-update porównuje Subject DN)."
            }
            Write-Ok 'Subject DN taki sam jak w poprzednim wydaniu'
        } else {
            Write-Warn2 'brak Subject DN poprzedniego wydania (pierwsze podpisanie) - zostanie zapisany w scripts\release-signing.json'
        }
        $Thumbprint = $cert.Thumbprint
    }

    Write-Step 'Podpis exe (teacherplay-app.exe, potem TeacherPlay.exe)'
    Invoke-SignFile $app $Thumbprint
    Invoke-SignFile $launcher $Thumbprint

    Write-Step 'Przebudowa archiwum i instalatora z podpisanych exe'
    if ($DryRun) {
        Write-Host "    [próba] nowy $(Split-Path $zip -Leaf) z bin\$($script:AppExe) + licenses\ ($($script:LicenseFiles.Keys -join ', '); atomowa podmiana)"
        $signArgs = Get-IsccSignArgs $script:SignToolPath $(if ($Thumbprint) { $Thumbprint } else { '<odcisk>' })
        Write-Host "    [próba] $Iscc /Q /DAppVersion=$Version /DBinDir=$bin /DOutDir=<katalog tymczasowy> $($signArgs[0]) `"$($signArgs[1])`" installer\TeacherPlay.iss"
        Write-Host "    [próba] -> podpis Setup i unins000.exe przez ISCC, kontrola, atomowa podmiana $(Split-Path $setup -Leaf)"
    } else {
        New-AppZip $zip (Get-AppZipFiles $bin)
        Write-Ok "$(Split-Path $zip -Leaf) z podpisanym exe"
        $setupStage = Join-Path $relDir "installer.tmp-$PID"
        if (Test-Path -LiteralPath $setupStage) { Remove-Item -LiteralPath $setupStage -Recurse -Force }
        New-Item -ItemType Directory $setupStage | Out-Null
        try {
            # /DSign: ISCC podpisuje Setup i deinstalator (unins000.exe) w trakcie
            # kompilacji; Invoke-SignFile niżej sprawdza podpis (już podpisany = pominięty).
            $newSetup = Invoke-Iscc $Iscc $Version $bin $setupStage (Get-IsccSignArgs $script:SignToolPath $Thumbprint)
            Assert-SizeBudget $newSetup $script:Budget.Installer (Split-Path $newSetup -Leaf)
            Write-Step 'Podpis instalatora'
            Invoke-SignFile $newSetup $Thumbprint
            Move-Atomic $newSetup $setup
        } finally {
            Remove-Item -LiteralPath $setupStage -Recurse -Force -ErrorAction SilentlyContinue
        }
    }

    Write-Step 'Kontrola końcowa (signtool verify /pa)'
    if ($DryRun) {
        Write-Host '    [próba] signtool verify /pa /v dla 3 plików, ten sam certyfikat, znacznik czasu, SHA-256'
    } else {
        $states = @($app, $launcher, $setup) | ForEach-Object { Get-SignatureState $_ $script:SignToolPath }
        foreach ($s in $states) {
            if ($s.Problems) { Stop-Release "$(Split-Path $s.Path -Leaf): $($s.Problems -join '; ')" }
            if ($s.Thumbprint -ne $Thumbprint) { Stop-Release "$(Split-Path $s.Path -Leaf): inny certyfikat ($($s.Thumbprint))" }
            Write-Ok "$(Split-Path $s.Path -Leaf): Valid, SHA-256, znacznik czasu"
        }
        Assert-ProductVersion $app $Version
        $entries = Test-AppZip $zip
        Write-Ok "$(Split-Path $zip -Leaf): $($entries -join ', ')"

        if (-not $ExpectedSubject) {
            Save-SigningConfig $Thumbprint $cert.Subject
            Write-Warn2 "zapisano Subject DN w scripts\release-signing.json - zatwierdź ten plik (commit)"
        } elseif ($cfg.thumbprint -ne $Thumbprint -and $cfg.subject -ceq $cert.Subject) {
            Save-SigningConfig $Thumbprint $cert.Subject
            Write-Warn2 'nowy odcisk certyfikatu (odnowienie, ten sam Subject DN) zapisany w release-signing.json - zatwierdź ten plik'
        }

        $info.signed = $true
        foreach ($f in @($app, $launcher, $zip, $setup)) {
            $rel = $f.Substring($relDir.Length + 1)
            $info.files | Add-Member -NotePropertyName $rel -NotePropertyValue ([pscustomobject]@{ sha256 = (Get-Sha256 $f); size = (Get-Item -LiteralPath $f).Length }) -Force
        }
        $info | Add-Member -NotePropertyName signedAt -NotePropertyValue ((Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')) -Force
        $info | Add-Member -NotePropertyName subject -NotePropertyValue $cert.Subject -Force
        $tmpInfo = "$infoPath.tmp-$PID"
        [IO.File]::WriteAllText($tmpInfo, ($info | ConvertTo-Json -Depth 5) + "`n", (New-Object Text.UTF8Encoding($false)))
        Move-Atomic $tmpInfo $infoPath
    }

    Write-Host ''
    if ($DryRun) {
        Write-Host 'PRÓBA zakończona - niczego nie podpisano.' -ForegroundColor Green
    } else {
        Write-Host "GOTOWE: wydanie $Version podpisane w $relDir" -ForegroundColor Green
        Write-Host "Dalej: .\scripts\publish.ps1 -Version $Version -DryRun, potem bez -DryRun"
    }
    exit 0
} catch {
    Write-Host ''
    Write-Host "$($_.Exception.Message)" -ForegroundColor Red
    Write-Host 'Podpisywanie PRZERWANE. Pliki niepodpisane w całości zostały w poprzednim stanie; skrypt można uruchomić ponownie.' -ForegroundColor Red
    exit 1
}
