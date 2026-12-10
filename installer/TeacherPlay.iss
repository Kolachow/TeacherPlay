; ============================================================================
; TeacherPlay – instalator Inno Setup 6 (PLAN.md §4.1, §4.4).
; Licencja: GPL-3.0-or-later.
;
; Kompilacja (z katalogu repozytorium, po cargo build --release):
;   D:\DevTools\InnoSetup6\ISCC.exe installer\TeacherPlay.iss
; Opcjonalne parametry preprocesora:
;   /DAppVersion=1.2.3          wersja (domyślnie z [workspace.package] w Cargo.toml)
;   /DBinDir=<katalog>          katalog z TeacherPlay.exe i teacherplay-app.exe
;   /DOutDir=<katalog>          katalog wynikowy setup.exe
;   /DLicenseDir=<katalog>      LICENSE, THIRD-PARTY-NOTICES.txt, LICENSE-graphics.txt
;                               (domyślnie pliki z repozytorium)
;   /DSign /S"tpsign=<komenda>" podpis Setup i unins000.exe (scripts\sign.ps1)
; Własny parametr instalatora: /TPNOCHECK – bez sprawdzania nowszej wersji
; na GitHubie (include\github-check.iss; dodawany przy przełączeniu).
;
; Układ instalacji:
;   Tylko dla mnie:  %LOCALAPPDATA%\Programs\TeacherPlay\
;                      TeacherPlay.exe, launcher.json {"scope":"per-user"},
;                      current.json, versions\<wersja>\teacherplay-app.exe
;   Dla wszystkich:  %ProgramFiles%\TeacherPlay\
;                      TeacherPlay.exe, launcher.json {"scope":"all-users",
;                      "min_version":"<próg>"} (include\state.iss; launcher nie
;                      uruchomi niższej wersji z versions\ – W1; próg tylko
;                      z danych administratora i nigdy nie spada – P2-W3)
;                    %ProgramData%\TeacherPlay\   (właściciel Administratorzy;
;                      Users: pliki stanu i zawartość versions\ – modyfikacja,
;                      same katalogi – bez usuwania i zmiany nazwy, W2; tp-update
;                      bez UAC; launcher sprawdza podpis i wersję przed startem)
;                      current.json, versions\<wersja>\teacherplay-app.exe
;                    HKLM\Software\TeacherPlay\InstallDir – zaufany launcher dla
;                      startu programu z pominięciem launchera (K1)
;   Skróty i okno programu mają AppUserModelID {#AppUserModelID}; przypięcie
;   okna do paska wskazuje launcher (K1, tp_launcher::shell).
;
; Zasady bezpieczeństwa danych:
; - Instalator nigdy nie dotyka %APPDATA%\TeacherPlay (brak InstallDelete).
; - Skrót na pulpicie powstaje tylko, gdy go nie ma; nigdy nie jest odtwarzany
;   ani nadpisywany (przy reinstalacji zostaje na swoim miejscu).
; - current.json zapisywany atomowo (plik tymczasowy + MoveFileEx) pod
;   blokadą current.lock wspólną z launcherem i tp-update (D4).
; ============================================================================

#define AppName "TeacherPlay"
#define AppPublisher "Kolachow"
#define AppURL "https://github.com/Kolachow/TeacherPlay"
#define LauncherExe "TeacherPlay.exe"
#define AppExe "teacherplay-app.exe"
; GUID z AppId (stały na zawsze); używany też w include\uninstall.iss.
#define AppGuid "87809283-704B-4EC6-9186-2BB2F7D5C21C"
; Stały identyfikator aplikacji dla paska zadań (= tp_launcher::shell).
#define AppUserModelID "TeacherPlay.TeacherPlay"
; Nazwa pliku listy skoków Windows dla AppUserModelID (P2-D1, include\uninstall.iss):
; %APPDATA%\Microsoft\Windows\Recent\AutomaticDestinations\<skrót>.automaticDestinations-ms
; (i CustomDestinations\<skrót>.customDestinations-ms). Skrót = CRC-64 (odwrócony wielomian
; 0x92C64265D32139A4, start 0xFFFFFFFFFFFFFFFF, bez końcowego XOR) z AppUserModelID wielkimi
; literami w UTF-16LE, zapisany jako 16 cyfr szesnastkowych małymi literami. Algorytm
; potwierdzony na plikach list skoków (np. Microsoft.Windows.Explorer → f01b4d95cf55d32a).
; build-release.ps1 (Assert-JumpListHash) sprawdza, że wartość odpowiada AppUserModelID.
#define JumpListAppIdHash "ae097f1ec3460450"

#ifndef BinDir
  #define BinDir "D:\DevCache\cargo-target\release"
#endif
#ifndef OutDir
  #define OutDir "D:\DevCache\installer"
#endif
; Pliki licencji: z katalogu wydania (/DLicenseDir=<wydanie>\licenses, build-release.ps1
; i sign.ps1 – nazwy jak w {app}), w buildzie deweloperskim z repozytorium.
#ifdef LicenseDir
  #define LicSrc LicenseDir + "\LICENSE"
  #define NoticesSrc LicenseDir + "\THIRD-PARTY-NOTICES.txt"
  #define GraphicsLicSrc LicenseDir + "\LICENSE-graphics.txt"
#else
  #define LicSrc "..\LICENSE"
  #define NoticesSrc "..\THIRD-PARTY-NOTICES.txt"
  #define GraphicsLicSrc "..\assets\LICENSE"
#endif

; Wersja z Cargo.toml: klucz version w sekcji [workspace.package]
; (składnia TOML jest tu zgodna z INI; cudzysłowy są obcinane).
#ifndef AppVersion
  #define AppVersion StringChange(Trim(ReadIni(AddBackslash(SourcePath) + "..\Cargo.toml", "workspace.package", "version", "")), '"', "")
#endif
#if AppVersion == ""
  #error Nie znaleziono wersji w Cargo.toml
#endif

[Setup]
; AppId jest stały na zawsze – po nim Inno rozpoznaje reinstalację.
AppId={{{#AppGuid}}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
AppCopyright=GPL-3.0-or-later
VersionInfoVersion={#AppVersion}
VersionInfoProductName={#AppName}
VersionInfoDescription={#AppName} Setup
LicenseFile=..\LICENSE

; Wybór „Tylko dla mnie” / „Dla wszystkich” (okno dialogowe; z wiersza
; poleceń także /CURRENTUSER i /ALLUSERS – przydatne w testach i przy
; przełączaniu na nowszy instalator).
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline dialog
; {autopf} = %LOCALAPPDATA%\Programs albo %ProgramFiles%.
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
DisableReadyPage=no

ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0

; Język: okno wyboru na starcie, domyślnie język interfejsu Windows.
ShowLanguageDialog=yes
LanguageDetectionMethod=uilanguage

; Uruchomiony program blokujący pliki: zamknięcie przez Restart Manager,
; bez automatycznego ponownego uruchamiania.
CloseApplications=yes
RestartApplications=no

WizardStyle=modern
WizardImageFile=..\assets\brand\installer\wizard-image-100.bmp,..\assets\brand\installer\wizard-image-125.bmp,..\assets\brand\installer\wizard-image-150.bmp,..\assets\brand\installer\wizard-image-200.bmp
WizardSmallImageFile=..\assets\brand\installer\wizard-small-100.bmp,..\assets\brand\installer\wizard-small-125.bmp,..\assets\brand\installer\wizard-small-150.bmp,..\assets\brand\installer\wizard-small-200.bmp
SetupIconFile=..\assets\brand\app.ico
UninstallDisplayIcon={app}\{#LauncherExe}
UninstallDisplayName={#AppName}
; Log deinstalacji (%TEMP%\Uninstall Log *.txt) przy uruchomieniu z „Programy
; i funkcje”; kontrola „nic nie zostało” zapisuje w nim pozostałości.
UninstallLogging=yes

#ifdef Sign
; Podpis Setup i deinstalatora (unins000.exe) w trakcie kompilacji – tylko
; z scripts\sign.ps1: /DSign /S"tpsign=<signtool> sign /fd sha256 /tr ... $f".
; Build deweloperski (bez /DSign) kompiluje się bez podpisu.
SignTool=tpsign
SignedUninstaller=yes
#endif

OutputDir={#OutDir}
OutputBaseFilename=TeacherPlay-{#AppVersion}-setup
Compression=lzma2/max
SolidCompression=yes

[Languages]
; Wbudowane tłumaczenia Inno + własne komunikaty z installer\languages\.
; Nazwy (pl, en, …) = kody języków programu; trafiają do rejestru jako
; ustawienie początkowe (wartość Language).
; Angielski MUSI być pierwszy: przy języku Windows spoza tej listy Inno
; wybiera pierwszy wpis (decyzja autora 10.12.2026: EN, jak program
; i launcher – HKCU → HKLM → Windows → EN). Obsługiwany język systemu jest
; nadal wybierany według LanguageDetectionMethod=uilanguage.
Name: "en"; MessagesFile: "compiler:Default.isl,languages\en.isl"
Name: "pl"; MessagesFile: "compiler:Languages\Polish.isl,languages\pl.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl,languages\es.isl"
Name: "it"; MessagesFile: "compiler:Languages\Italian.isl,languages\it.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl,languages\fr.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl,languages\de.isl"

[Tasks]
; Pole pokazywane tylko, gdy skrótu jeszcze nie ma.
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Check: not DesktopShortcutExists

[Dirs]
; Dla wszystkich: katalog stanu %ProgramData%\TeacherPlay i versions\ tworzy
; i zabezpiecza kod (include\state.iss, PrepareToInstall): Users mogą tworzyć
; i zmieniać pliki w środku (decyzja autora 10.12.2026: versions\ zapisywalny,
; aktualizacja bez UAC), ale nie mogą usunąć ani przemianować samego katalogu
; TeacherPlay ani versions\ (W2 – podmiana na junction).
Name: "{code:StateDir}\versions"

[Files]
; Launcher – stała ścieżka, cel skrótu.
Source: "{#BinDir}\{#LauncherExe}"; DestDir: "{app}"; Flags: ignoreversion
; Program – wersjonowany katalog w katalogu stanu.
Source: "{#BinDir}\{#AppExe}"; DestDir: "{code:StateDir}\versions\{#AppVersion}"; Flags: ignoreversion
; Tryb instalacji dla launchera (InstallLayout::detect). „Dla wszystkich”: istniejący
; launcher.json (z progiem min_version) nie jest nadpisywany plikiem bez progu – nowy
; próg zapisuje atomowo state.iss w ssPostInstall; przy błędzie zapisu zostaje stary,
; więc próg nie spada (P2-W3).
Source: "launcher-all-users.json"; DestDir: "{app}"; DestName: "launcher.json"; Flags: ignoreversion onlyifdoesntexist; Check: IsAdminInstallMode
Source: "launcher-per-user.json"; DestDir: "{app}"; DestName: "launcher.json"; Flags: ignoreversion; Check: not IsAdminInstallMode
; Licencje: GPL, bibliotek stron trzecich (scripts\third-party-notices.ps1; build-release.ps1
; sprawdza aktualność) i grafik (CC BY-SA 4.0) – decyzja autora 10.12.2026 (D8). Te same
; pliki w archiwum aktualizacji (release-common.ps1, Get-AppZipFiles).
Source: "{#LicSrc}"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "{#NoticesSrc}"; DestDir: "{app}"; DestName: "THIRD-PARTY-NOTICES.txt"; Flags: ignoreversion
Source: "{#GraphicsLicSrc}"; DestDir: "{app}"; DestName: "LICENSE-graphics.txt"; Flags: ignoreversion

[Icons]
; AppUserModelID = tp_launcher::shell::APP_USER_MODEL_ID (program ustawia go na oknie
; razem z RelaunchCommand = launcher), więc przypięcie działającego okna do paska
; zadań wskazuje launcher, a nie versions\<wersja>\teacherplay-app.exe (K1,
; docs\review-faza7.md; test aumid_zgodny_z_instalatorem).
; Skrót na pulpicie: bez parametrów (program startuje bez pliku i bez
; odtwarzania), tworzony tylko gdy go nie ma, nigdy nie odtwarzany przy
; reinstalacji. uninsneveruninstall – usuwa go wyłącznie kod deinstalacji
; (include\uninstall.iss), zgodnie z PLAN.md §4.5.
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#LauncherExe}"; WorkingDir: "{app}"; Comment: "{cm:AppComment}"; AppUserModelID: "{#AppUserModelID}"; Tasks: desktopicon; Check: not DesktopShortcutExists; Flags: uninsneveruninstall
; Menu Start (standardowo usuwane przez deinstalator). Odtwarzany przy każdej
; instalacji – po nim pasek zadań łączy okno programu z launcherem.
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#LauncherExe}"; WorkingDir: "{app}"; Comment: "{cm:AppComment}"; AppUserModelID: "{#AppUserModelID}"

[Registry]
; Język wybrany w instalatorze = ustawienie początkowe programu
; (HKA = HKCU dla „Tylko dla mnie”, HKLM dla „Dla wszystkich”).
Root: HKA; Subkey: "Software\{#AppName}"; ValueType: string; ValueName: "Language"; ValueData: "{language}"; Flags: uninsdeletevalue uninsdeletekeyifempty
; Katalog launchera (HKLM przy „Dla wszystkich” – zapis tylko dla administratorów).
; Program uruchomiony z pominięciem launchera (stare przypięcie do paska) uruchamia
; launcher z tej ścieżki, nigdy z %ProgramData% (K1; tp_launcher::client::StartPlan).
Root: HKA; Subkey: "Software\{#AppName}"; ValueType: string; ValueName: "InstallDir"; ValueData: "{app}"; Flags: uninsdeletevalue uninsdeletekeyifempty

[Run]
; Bez parametrów – bez odtwarzania; runasoriginaluser, żeby program nie
; działał jako administrator po instalacji „dla wszystkich”.
Filename: "{app}\{#LauncherExe}"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[Code]
const
  MOVEFILE_REPLACE_EXISTING = $1;
  MOVEFILE_WRITE_THROUGH = $8;

function MoveFileEx(Existing, New: String; Flags: DWORD): BOOL;
  external 'MoveFileExW@kernel32.dll stdcall';

{ Katalog stanu launchera: current.json i versions\. }
function StateDir(Param: String): String;
begin
  if IsAdminInstallMode then
    Result := ExpandConstant('{commonappdata}\{#AppName}')
  else
    Result := ExpandConstant('{app}');
end;

{ Czy skrót już istnieje (na pulpicie tego trybu albo użytkownika). }
function DesktopShortcutExists(): Boolean;
begin
  Result := FileExists(ExpandConstant('{autodesktop}\{#AppName}.lnk')) or
            FileExists(ExpandConstant('{userdesktop}\{#AppName}.lnk')) or
            FileExists(ExpandConstant('{commondesktop}\{#AppName}.lnk'));
end;

// ----------------------------------------------------------------------------
// Kod kolejnych zadań Fazy 6 (osobne pliki, zdarzenia przez <event('...')>):
// ----------------------------------------------------------------------------
// Sprawdzenie GitHub w limicie 3 s + przełączenie na nowszy instalator:
#include "include\github-check.iss"
// Katalog stanu: zabezpieczenie (W2), current.json pod blokadą current.lock (D4),
// launcher.json z min_version (W1). Po github-check.iss (porównanie SemVer).
#include "include\state.iss"
// Strona deinstalacji i czyste usuwanie:
#include "include\uninstall.iss"
