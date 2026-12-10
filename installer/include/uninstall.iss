// ============================================================================
// Strona deinstalacji i czyste usuwanie (PLAN.md §4.5).
//
// Przebieg:
//   InitializeUninstall
//     1. Zebranie miejsc z danymi (per-user: bieżący użytkownik; dla wszystkich:
//        każdy profil z HKLM\...\ProfileList, także niezaładowany).
//     2. Sprawdzenie, czy program działa (WMI): Przerwij / Ponów / Ignoruj.
//     3. Rozmiar biblioteki nagrań (liczony przed pokazaniem formularza).
//     4. Własny formularz (CreateCustomForm) w języku instalacji:
//        [x] Usuń pliki dźwiękowe skopiowane do programu (liczba, MB)
//        [x] Usuń moje ustawienia i playlisty
//        [Wstecz] [Odinstaluj] [Anuluj]
//        Tryb cichy (/SILENT, /VERYSILENT) = oba zaznaczone; /KEEPAUDIO
//        i /KEEPCONFIG odznaczają odpowiednie pole (także w trybie z oknem).
//   usUninstall      – pierwsza próba usunięcia plików stanu launchera.
//   usPostUninstall  – (po usunięciu plików z [Files] przez Inno)
//     pliki stanu, %APPDATA%\TeacherPlay według wyboru, %LOCALAPPDATA%
//     i %TEMP%, skróty, lista skoków, rejestr, SHChangeNotify, na końcu kontrola „nic nie
//     zostało” – pozostałości trafiają do logu deinstalacji.
//
// Kombinacje (PLAN.md §4.5):
//   oba zaznaczone         – %APPDATA%\TeacherPlay w całości;
//   tylko „ustawienia”     – zostaje wyłącznie library\ z README.txt
//                            (pusta biblioteka nie zostaje);
//   tylko „pliki dźwiękowe” – usuwane library\ i cache\ (pochodna nagrań);
//                            baza, ustawienia, snapshots\ i logs\ zostają;
//   żadne                  – %APPDATA%\TeacherPlay bez zmian.
//   Zawsze: katalog instalacji (tylko znane pliki), %ProgramData%\TeacherPlay,
//   %LOCALAPPDATA%\TeacherPlay, %TEMP%\TeacherPlay*, skróty, lista skoków
//   (AutomaticDestinations/CustomDestinations dla AppUserModelID), rejestr.
//
// Bezpieczeństwo usuwania:
//   - Nigdy nie wchodzimy w dowiązania (junction, symlink): usuwane jest samo
//     dowiązanie, zawartość celu zostaje (atrybut REPARSE_POINT sprawdzany po
//     otwarciu uchwytu katalogu bez FILE_SHARE_DELETE – katalogu i jego
//     przodków nie da się wtedy podmienić; dodatkowo Inno włącza
//     RedirectionGuard). Gdy uchwytu nie da się otworzyć, katalog zostaje
//     w całości – bez wchodzenia w głąb (P2-W1), tylko wpis w logu.
//   - README.txt w zostawionej bibliotece (P2-W2): tylko we własnym profilu
//     (per-user albo profil administratora, który odinstalowuje); w profilach
//     innych użytkowników przy „dla wszystkich” – tylko wpis w logu. Zapis pod
//     uchwytem katalogu library bez FILE_SHARE_DELETE, plik tymczasowy
//     o losowej nazwie tworzony z CREATE_NEW.
//   - W katalogu instalacji ({app} może być dowolny, np. D:\) usuwane są
//     tylko znane nazwy; resztę usuwa Inno albo zostaje (wpis w logu).
//   - Ścieżki ogólne (katalog Windows, Program Files, korzeń profilu,
//     %APPDATA%, %TEMP% itd.) są odrzucane, nawet gdyby trafiły do listy.
//   - Pliki tylko do odczytu: zdejmowany atrybut (nie na dowiązaniach).
//   - Pliki zablokowane: 5 prób; potem w trybie „dla wszystkich” i tylko
//     w Program Files usunięcie przy ponownym uruchomieniu (MoveFileEx
//     DELAY_UNTIL_REBOOT); poza Program Files (profile użytkowników,
//     %ProgramData%\TeacherPlay, TEMP) i w trybie per-user tylko wpis w logu
//     – K2: SYSTEM po restarcie poszedłby za junction podłożonym przez
//     użytkownika.
//   - Dane profilu, z którego korzysta inna instalacja TeacherPlay
//     (per-user u tego użytkownika albo – przy deinstalacji per-user –
//     instalacja „dla wszystkich”), nie są usuwane automatycznie.
//   - Rejestr niezaładowanych profili nie jest ładowany (RegLoadKey grozi
//     zablokowaniem profilu); program zapisuje HKCU tylko w instalacji
//     per-user, a takie profile i tak są pomijane.
// ============================================================================
[Code]
const
  TPU_ATTR_READONLY = $1;
  TPU_ATTR_DIRECTORY = $10;
  TPU_ATTR_NORMAL = $80;
  TPU_ATTR_REPARSE = $400;
  TPU_FILE_LIST_DIRECTORY = $1;
  TPU_FILE_READ_ATTRIBUTES = $80;
  TPU_SHARE_READ_WRITE = $3;          // bez FILE_SHARE_DELETE
  TPU_OPEN_EXISTING = 3;
  TPU_FLAG_BACKUP_SEMANTICS = $02000000;
  TPU_FLAG_OPEN_REPARSE_POINT = $00200000;
  TPU_GENERIC_WRITE = $40000000;
  TPU_CREATE_NEW = 1;
  TPU_MOVEFILE_DELAY_UNTIL_REBOOT = $4;
  TPU_SHCNE_ASSOCCHANGED = $08000000;
  TPU_SHCNF_IDLIST = $0;
  TPU_PROFILE_LIST = 'SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList';
  TPU_UNINSTALL_KEY = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{{#AppGuid}}_is1';
  TPU_SHELL_FOLDERS = 'Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders';

var
  // Wybór użytkownika (albo parametry trybu cichego).
  TPUDeleteAudio, TPUDeleteConfig: Boolean;
  // Per-user: na komputerze jest też instalacja „dla wszystkich” (te same dane).
  TPUSharedData: Boolean;
  // Katalogi %APPDATA% (Roaming) i %LOCALAPPDATA% profili do sprzątnięcia
  // (bez końcówki \TeacherPlay) oraz katalogi TEMP.
  TPURoaming, TPULocal, TPUTemp: TArrayOfString;
  // Gałęzie rejestru użytkowników do sprzątnięcia: '' = HKCU, inaczej SID w HKU.
  TPUHives: TArrayOfString;
  // Skróty, które uznaliśmy za nasze (do kontroli końcowej).
  TPUShortcuts: TArrayOfString;
  // Biblioteka nagrań (do formularza).
  TPUAudioFiles: Integer;
  TPUAudioBytes: Int64;
  // Ścieżki, których nie wolno usuwać ani w które nie wolno wejść (małe litery).
  TPUForbidden: TArrayOfString;

function TPUGetFileAttributes(lpFileName: String): LongInt;
  external 'GetFileAttributesW@kernel32.dll stdcall';
function TPUSetFileAttributes(lpFileName: String; dwFileAttributes: DWORD): BOOL;
  external 'SetFileAttributesW@kernel32.dll stdcall';
function TPUCreateFile(lpFileName: String; dwDesiredAccess, dwShareMode, lpSecurityAttributes,
  dwCreationDisposition, dwFlagsAndAttributes, hTemplateFile: DWORD): LongInt;
  external 'CreateFileW@kernel32.dll stdcall';
function TPUCloseHandle(hObject: LongInt): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';
function TPUMoveFileDelayed(lpExistingFileName: String; lpNewFileName: LongInt; dwFlags: DWORD): BOOL;
  external 'MoveFileExW@kernel32.dll stdcall';
procedure TPUSHChangeNotify(wEventId: LongInt; uFlags: DWORD; dwItem1, dwItem2: LongInt);
  external 'SHChangeNotify@shell32.dll stdcall';

// ---------------------------------------------------------------------------
// Narzędzia
// ---------------------------------------------------------------------------

function TPUNorm(const Path: String): String;
begin
  Result := Lowercase(RemoveBackslashUnlessRoot(Trim(Path)));
end;

procedure TPUAppend(var Arr: TArrayOfString; const S: String);
var
  N: Integer;
begin
  N := GetArrayLength(Arr);
  SetArrayLength(Arr, N + 1);
  Arr[N] := S;
end;

// Dodaje ścieżkę, jeśli jej jeszcze nie ma (porównanie bez wielkości liter).
procedure TPUAddUnique(var Arr: TArrayOfString; const Path: String);
var
  I: Integer;
begin
  if Trim(Path) = '' then Exit;
  for I := 0 to GetArrayLength(Arr) - 1 do
    if TPUNorm(Arr[I]) = TPUNorm(Path) then Exit;
  TPUAppend(Arr, RemoveBackslashUnlessRoot(Trim(Path)));
end;

function TPUHasParam(const Name: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), Name) = 0 then
    begin
      Result := True;
      Exit;
    end;
end;

function TPUStartsWith(const S, Prefix: String): Boolean;
begin
  Result := (Length(S) >= Length(Prefix)) and
            (CompareText(Copy(S, 1, Length(Prefix)), Prefix) = 0);
end;

// Ścieżka bezwzględna: X:\... albo \\serwer\...
function TPUIsAbsolute(const Path: String): Boolean;
begin
  Result := ((Length(Path) >= 3) and (Path[2] = ':') and (Path[3] = '\')) or
            TPUStartsWith(Path, '\\');
end;

function TPUExists(const Path: String): Boolean;
begin
  Result := TPUGetFileAttributes(Path) <> -1;
end;

function TPUIsReparse(const Path: String): Boolean;
var
  A: LongInt;
begin
  A := TPUGetFileAttributes(Path);
  Result := (A <> -1) and ((A and TPU_ATTR_REPARSE) <> 0);
end;

function TPUIsRealDir(const Path: String): Boolean;
var
  A: LongInt;
begin
  A := TPUGetFileAttributes(Path);
  Result := (A <> -1) and ((A and TPU_ATTR_DIRECTORY) <> 0) and ((A and TPU_ATTR_REPARSE) = 0);
end;

// Lista ścieżek ogólnych, których nigdy nie usuwamy (ochrona przed błędem
// w budowaniu ścieżek). Uzupełniana o korzenie profili przy zbieraniu.
procedure TPUInitForbidden();
begin
  SetArrayLength(TPUForbidden, 0);
  TPUAddUnique(TPUForbidden, ExpandConstant('{win}'));
  TPUAddUnique(TPUForbidden, ExpandConstant('{sys}'));
  TPUAddUnique(TPUForbidden, ExpandConstant('{commonpf64}'));
  TPUAddUnique(TPUForbidden, ExpandConstant('{commonpf32}'));
  TPUAddUnique(TPUForbidden, ExpandConstant('{commonappdata}'));
  TPUAddUnique(TPUForbidden, ExpandConstant('{commondesktop}'));
  TPUAddUnique(TPUForbidden, ExpandConstant('{commonprograms}'));
  TPUAddUnique(TPUForbidden, ExpandConstant('{userappdata}'));
  TPUAddUnique(TPUForbidden, ExpandConstant('{localappdata}'));
  TPUAddUnique(TPUForbidden, ExpandConstant('{localappdata}\Programs'));
  TPUAddUnique(TPUForbidden, ExpandConstant('{userdesktop}'));
  TPUAddUnique(TPUForbidden, ExpandConstant('{userprograms}'));
  TPUAddUnique(TPUForbidden, ExpandConstant('{%USERPROFILE}'));
  TPUAddUnique(TPUForbidden, GetTempDir());
end;

// Czy ścieżkę wolno usuwać: bezwzględna, nie korzeń dysku, nie ścieżka
// ogólna z listy TPUForbidden.
function TPUSafeTarget(const Path: String): Boolean;
var
  I: Integer;
  N: String;
begin
  Result := False;
  N := TPUNorm(Path);
  if not TPUIsAbsolute(N) then Exit;
  if Length(N) <= 3 then Exit;                    // C:\
  if Length(ExtractFileName(N)) = 0 then Exit;
  for I := 0 to GetArrayLength(TPUForbidden) - 1 do
    if TPUNorm(TPUForbidden[I]) = N then Exit;
  Result := True;
end;

// ---------------------------------------------------------------------------
// Usuwanie odporne na blokady, atrybut tylko do odczytu i dowiązania
// ---------------------------------------------------------------------------

// Czy wolno zaplanować usunięcie Path przy ponownym uruchomieniu (K2,
// docs\review-faza7.md). Usunięcie wykonuje wtedy smss.exe jako SYSTEM, po
// samej ścieżce, bez ochrony uchwytem i bez RedirectionGuard – zwykły
// użytkownik, który kontroluje katalog nadrzędny (swój profil,
// %ProgramData%\TeacherPlay), mógłby do tego czasu podmienić go na junction
// i usunąć dowolny plik systemu. Dlatego tylko „dla wszystkich” i tylko
// w Program Files (zapis wyłącznie dla administratorów).
function TPUMayDelayDelete(const Path: String; AdminMode: Boolean): Boolean;
var
  N, Root: String;
  I: Integer;
  Roots: TArrayOfString;
begin
  Result := False;
  if not AdminMode then Exit;
  N := TPUNorm(Path);
  if (Pos('\..', N) > 0) or not TPUIsAbsolute(N) then Exit;
  SetArrayLength(Roots, 2);
  Roots[0] := ExpandConstant('{commonpf64}');
  Roots[1] := ExpandConstant('{commonpf32}');
  for I := 0 to GetArrayLength(Roots) - 1 do
  begin
    Root := TPUNorm(Roots[I]);
    if (Root <> '') and TPUStartsWith(N, AddBackslash(Root)) then
    begin
      Result := True;
      Exit;
    end;
  end;
end;

// Nie udało się usunąć: w Program Files (tylko „dla wszystkich”) usunięcie przy
// ponownym uruchomieniu komputera (pliki przed katalogami – kolejność wywołań),
// wszędzie indziej tylko wpis w logu (TPUMayDelayDelete).
procedure TPULeave(const Path: String);
var
  Scheduled: Boolean;
begin
  Scheduled := False;
  if TPUMayDelayDelete(Path, IsAdminInstallMode) then
    if TPUMoveFileDelayed(Path, 0, TPU_MOVEFILE_DELAY_UNTIL_REBOOT) then
      Scheduled := True;
  if Scheduled then
    Log('TeacherPlay: zablokowane, usunięcie po ponownym uruchomieniu: ' + Path)
  else
    Log('TeacherPlay: nie udało się usunąć: ' + Path);
end;

// Zdjęcie atrybutu tylko do odczytu (nigdy na dowiązaniu – mogłoby to
// zmienić atrybuty celu).
procedure TPUClearReadOnly(const Path: String);
var
  A: LongInt;
begin
  A := TPUGetFileAttributes(Path);
  if (A = -1) or ((A and TPU_ATTR_REPARSE) <> 0) or ((A and TPU_ATTR_READONLY) = 0) then Exit;
  A := A and not TPU_ATTR_READONLY;
  if A = 0 then A := TPU_ATTR_NORMAL;
  TPUSetFileAttributes(Path, A);
end;

// Plik albo dowiązanie do pliku (DeleteFile usuwa samo dowiązanie).
function TPUDeleteFileRobust(const Path: String): Boolean;
var
  I: Integer;
begin
  Result := True;
  for I := 1 to 5 do
  begin
    if not TPUExists(Path) then Exit;
    if DeleteFile(Path) then Exit;
    TPUClearReadOnly(Path);
    if DeleteFile(Path) then Exit;
    Sleep(200);
  end;
  Result := not TPUExists(Path);
end;

// Pusty katalog albo dowiązanie katalogowe (RemoveDirectory usuwa samo
// dowiązanie, nigdy zawartości celu).
function TPURemoveDirRobust(const Path: String): Boolean;
var
  I: Integer;
begin
  Result := True;
  for I := 1 to 5 do
  begin
    if not TPUExists(Path) then Exit;
    if RemoveDir(Path) then Exit;
    TPUClearReadOnly(Path);
    if RemoveDir(Path) then Exit;
    Sleep(200);
  end;
  Result := not TPUExists(Path);
end;

// Rekurencyjne usuwanie pliku albo katalogu bez wchodzenia w dowiązania.
procedure TPUDeleteTreeInner(const Path: String);
var
  A, H, I: LongInt;
  FindRec: TFindRec;
  Names: TArrayOfString;
  IsLink: Boolean;
begin
  A := TPUGetFileAttributes(Path);
  if A = -1 then Exit;
  if (A and TPU_ATTR_DIRECTORY) = 0 then
  begin
    if not TPUDeleteFileRobust(Path) then TPULeave(Path);
    Exit;
  end;
  if (A and TPU_ATTR_REPARSE) <> 0 then
  begin
    Log('TeacherPlay: dowiązanie – usuwane samo dowiązanie, bez zawartości celu: ' + Path);
    if not TPURemoveDirRobust(Path) then TPULeave(Path);
    Exit;
  end;

  // Uchwyt bez FILE_SHARE_DELETE: dopóki jest otwarty, katalogu (i jego
  // przodków) nie da się przemianować ani zastąpić dowiązaniem.
  H := TPUCreateFile(Path, TPU_FILE_LIST_DIRECTORY or TPU_FILE_READ_ATTRIBUTES,
    TPU_SHARE_READ_WRITE, 0, TPU_OPEN_EXISTING,
    TPU_FLAG_BACKUP_SEMANTICS or TPU_FLAG_OPEN_REPARSE_POINT, 0);
  if H = -1 then
  begin
    // P2-W1 (docs\review-faza7.md): bez uchwytu katalog można w trakcie
    // przemianować i podmienić na junction, a kolejne ścieżki Path + '\...'
    // prowadziłyby do celu. Odmowę łatwo wymusić (cudzy uchwyt z prawem
    // DELETE), więc nie schodzimy w głąb i niczego pod tym katalogiem nie
    // usuwamy – katalog zostaje (kontrola końcowa wypisze go w logu).
    Log('TeacherPlay: nie można zablokować katalogu (błąd ' + IntToStr(DLLGetLastError) +
      ') – pominięty razem z zawartością: ' + Path);
    Exit;
  end;
  IsLink := False;
  try
    A := TPUGetFileAttributes(Path);
    if A = -1 then Exit;
    if ((A and TPU_ATTR_REPARSE) <> 0) or ((A and TPU_ATTR_DIRECTORY) = 0) then
      IsLink := True
    else
    begin
      SetArrayLength(Names, 0);
      if FindFirst(Path + '\*', FindRec) then
      try
        repeat
          if (FindRec.Name <> '.') and (FindRec.Name <> '..') then
            TPUAppend(Names, FindRec.Name);
        until not FindNext(FindRec);
      finally
        FindClose(FindRec);
      end;
      for I := 0 to GetArrayLength(Names) - 1 do
        TPUDeleteTreeInner(Path + '\' + Names[I]);
    end;
  finally
    TPUCloseHandle(H);
  end;

  if IsLink then
  begin
    // Podmieniony w trakcie: tylko dowiązanie (albo plik).
    if not DeleteFile(Path) then
      if not TPURemoveDirRobust(Path) then TPULeave(Path);
    Exit;
  end;
  if not TPURemoveDirRobust(Path) then TPULeave(Path);
end;

// Punkt wejścia: sprawdza, czy ścieżka jest dozwolona.
procedure TPUDeleteTree(const Path: String);
begin
  if not TPUExists(Path) then Exit;
  if not TPUSafeTarget(Path) then
  begin
    Log('TeacherPlay: odmowa usunięcia ścieżki ogólnej: ' + Path);
    Exit;
  end;
  TPUDeleteTreeInner(Path);
end;

// Wpisy %TEMP%\TeacherPlay* należące do programu: dokładnie „TeacherPlay”
// albo „TeacherPlay” + jeden z „-_. ” (nie np. „TeacherPlayground”).
function TPUIsOurTempName(const Name: String): Boolean;
var
  C: Char;
begin
  Result := False;
  if not TPUStartsWith(Name, 'TeacherPlay') then Exit;
  if Length(Name) = Length('TeacherPlay') then
  begin
    Result := True;
    Exit;
  end;
  C := Name[Length('TeacherPlay') + 1];
  Result := (C = '-') or (C = '_') or (C = '.') or (C = ' ');
end;

procedure TPUListOurTemp(const TempDir: String; var Found: TArrayOfString);
var
  FindRec: TFindRec;
begin
  if not TPUIsRealDir(TempDir) then Exit;
  if FindFirst(AddBackslash(TempDir) + 'TeacherPlay*', FindRec) then
  try
    repeat
      if TPUIsOurTempName(FindRec.Name) then
        TPUAppend(Found, AddBackslash(TempDir) + FindRec.Name);
    until not FindNext(FindRec);
  finally
    FindClose(FindRec);
  end;
end;

// Liczba plików i bajtów (bez wchodzenia w dowiązania).
procedure TPUCountFiles(const Dir: String; var Files: Integer; var Bytes: Int64);
var
  FindRec: TFindRec;
begin
  if not TPUIsRealDir(Dir) then Exit;
  if FindFirst(Dir + '\*', FindRec) then
  try
    repeat
      if (FindRec.Name <> '.') and (FindRec.Name <> '..') then
      begin
        // Dowiązania pomijamy – ich cel nie będzie usuwany.
        if (FindRec.Attributes and TPU_ATTR_REPARSE) = 0 then
        begin
          if (FindRec.Attributes and TPU_ATTR_DIRECTORY) <> 0 then
            TPUCountFiles(Dir + '\' + FindRec.Name, Files, Bytes)
          else
          begin
            Files := Files + 1;
            Bytes := Bytes + Int64(FindRec.SizeHigh) * 65536 * 65536 + Int64(FindRec.SizeLow);
          end;
        end;
      end;
    until not FindNext(FindRec);
  finally
    FindClose(FindRec);
  end;
end;

// Do logu: zawartość pozostałego katalogu (najwyżej Limit wpisów).
procedure TPULogTree(const Path: String; var Limit: Integer);
var
  FindRec: TFindRec;
begin
  if Limit <= 0 then Exit;
  Log('TeacherPlay: POZOSTAŁO: ' + Path);
  Limit := Limit - 1;
  if not TPUIsRealDir(Path) then Exit;
  if FindFirst(Path + '\*', FindRec) then
  try
    repeat
      if (FindRec.Name <> '.') and (FindRec.Name <> '..') then
        TPULogTree(Path + '\' + FindRec.Name, Limit);
    until (Limit <= 0) or not FindNext(FindRec);
  finally
    FindClose(FindRec);
  end;
end;

// ---------------------------------------------------------------------------
// Profile użytkowników
// ---------------------------------------------------------------------------

// %SystemDrive% / %SystemRoot% w ProfileImagePath; '' gdy zostały inne zmienne.
function TPUExpandProfilePath(const Raw: String): String;
begin
  Result := Raw;
  StringChangeEx(Result, '%SystemDrive%', ExpandConstant('{%SystemDrive}'), True);
  StringChangeEx(Result, '%SYSTEMDRIVE%', ExpandConstant('{%SystemDrive}'), True);
  StringChangeEx(Result, '%SystemRoot%', ExpandConstant('{win}'), True);
  StringChangeEx(Result, '%SYSTEMROOT%', ExpandConstant('{win}'), True);
  if Pos('%', Result) > 0 then Result := '';
end;

// Czy użytkownik ma własną instalację TeacherPlay „tylko dla mnie”
// (korzysta z tych samych danych w %APPDATA%).
function TPUProfileHasPerUserInstall(const Sid, ProfileDir: String): Boolean;
begin
  Result := FileExists(ProfileDir + '\AppData\Local\Programs\TeacherPlay\TeacherPlay.exe');
  if (not Result) and (Sid <> '') then
    Result := RegKeyExists(HKU, Sid + '\' + TPU_UNINSTALL_KEY);
end;

procedure TPUAddProfileFolders(const Sid, ProfileDir: String);
var
  S: String;
  I, N: Integer;
begin
  TPUAddUnique(TPUForbidden, ProfileDir);
  TPUAddUnique(TPURoaming, ProfileDir + '\AppData\Roaming');
  TPUAddUnique(TPULocal, ProfileDir + '\AppData\Local');
  // Profil załadowany (użytkownik zalogowany): przekierowane foldery.
  // Wartości pochodzą z gałęzi użytkownika (może je zmienić), więc tylko
  // wewnątrz jego profilu albo na udziale sieciowym (Folder Redirection) –
  // nigdy w profilu innego użytkownika.
  if (Sid <> '') and RegKeyExists(HKU, Sid) then
  begin
    TPUAddUnique(TPUHives, Sid);
    if RegQueryStringValue(HKU, Sid + '\' + TPU_SHELL_FOLDERS, 'AppData', S) then
      if TPUStartsWith(S, '\\') or TPUStartsWith(S, ProfileDir + '\') then
        TPUAddUnique(TPURoaming, S);
    if RegQueryStringValue(HKU, Sid + '\' + TPU_SHELL_FOLDERS, 'Local AppData', S) then
      if TPUStartsWith(S, '\\') or TPUStartsWith(S, ProfileDir + '\') then
        TPUAddUnique(TPULocal, S);
  end;
  N := GetArrayLength(TPULocal);
  for I := 0 to N - 1 do
    TPUAddUnique(TPUTemp, TPULocal[I] + '\Temp');
end;

// Zbiera miejsca z danymi programu.
procedure TPUCollectLocations();
var
  Sids: TArrayOfString;
  I: Integer;
  Sid, LSid, Raw, P: String;
begin
  SetArrayLength(TPURoaming, 0);
  SetArrayLength(TPULocal, 0);
  SetArrayLength(TPUTemp, 0);
  SetArrayLength(TPUHives, 0);
  TPUInitForbidden();
  TPUSharedData := False;

  if not IsAdminInstallMode then
  begin
    // Tylko dla mnie: bieżący użytkownik.
    TPUAddUnique(TPURoaming, ExpandConstant('{userappdata}'));
    TPUAddUnique(TPULocal, ExpandConstant('{localappdata}'));
    TPUAddUnique(TPUTemp, GetTempDir());
    TPUAddUnique(TPUTemp, ExpandConstant('{localappdata}\Temp'));
    TPUAppend(TPUHives, '');
    // Instalacja „dla wszystkich” korzysta z tego samego %APPDATA%.
    TPUSharedData := RegKeyExists(HKLM64, TPU_UNINSTALL_KEY);
    if TPUSharedData then
      Log('TeacherPlay: jest też instalacja „dla wszystkich” – dane domyślnie zostają');
    Exit;
  end;

  // Dla wszystkich: każdy profil z ProfileList (także niezaładowany).
  if RegGetSubkeyNames(HKLM64, TPU_PROFILE_LIST, Sids) then
    for I := 0 to GetArrayLength(Sids) - 1 do
    begin
      Sid := Sids[I];
      LSid := Lowercase(Sid);
      // Tylko konta ludzi: lokalne/domenowe (S-1-5-21-) i Entra ID (S-1-12-1-).
      if not (TPUStartsWith(LSid, 's-1-5-21-') or TPUStartsWith(LSid, 's-1-12-1-')) then Continue;
      if Pos('.bak', LSid) > 0 then Continue;
      if not RegQueryStringValue(HKLM64, TPU_PROFILE_LIST + '\' + Sid, 'ProfileImagePath', Raw) then Continue;
      P := RemoveBackslashUnlessRoot(TPUExpandProfilePath(Raw));
      if (P = '') or not TPUIsAbsolute(P) or (Length(P) <= 3) then
      begin
        Log('TeacherPlay: pominięty profil ' + Sid + ' (nieznana ścieżka: ' + Raw + ')');
        Continue;
      end;
      if not DirExists(P) then Continue;
      if TPUProfileHasPerUserInstall(Sid, P) then
      begin
        Log('TeacherPlay: pominięty profil ' + P + ' – ma własną instalację TeacherPlay (dane zostają)');
        TPUAddUnique(TPUForbidden, P);
        Continue;
      end;
      TPUAddProfileFolders(Sid, P);
    end
  else
    Log('TeacherPlay: brak dostępu do ProfileList');

  // Użytkownik uruchamiający deinstalator (zwykle już jest na liście).
  if FileExists(ExpandConstant('{localappdata}\Programs\TeacherPlay\TeacherPlay.exe')) or
     RegKeyExists(HKCU, TPU_UNINSTALL_KEY) then
    Log('TeacherPlay: bieżący użytkownik ma instalację per-user – jego dane zostają')
  else
  begin
    TPUAddUnique(TPURoaming, ExpandConstant('{userappdata}'));
    TPUAddUnique(TPULocal, ExpandConstant('{localappdata}'));
    TPUAddUnique(TPUTemp, ExpandConstant('{localappdata}\Temp'));
    TPUAddUnique(TPUTemp, GetTempDir());
    TPUAppend(TPUHives, '');
  end;
end;

// ---------------------------------------------------------------------------
// Działający program
// ---------------------------------------------------------------------------

// Czy działa launcher albo program z tej instalacji (WMI, wszystkie sesje).
function TPUAppRunning(): Boolean;
var
  Locator, Svc, Items, Item: Variant;
  I: Integer;
  Path, App, State: String;
begin
  Result := False;
  App := AddBackslash(ExpandConstant('{app}'));
  State := AddBackslash(StateDir(''));
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Svc := Locator.ConnectServer('.', 'root\CIMV2');
    Items := Svc.ExecQuery('SELECT ProcessId, ExecutablePath FROM Win32_Process ' +
      'WHERE Name = ''teacherplay-app.exe'' OR Name = ''TeacherPlay.exe''');
    for I := 0 to Items.Count - 1 do
    begin
      Item := Items.ItemIndex(I);
      Path := '';
      try
        Path := Item.ExecutablePath;
      except
        Path := '';
      end;
      if (Path <> '') and (TPUStartsWith(Path, App) or TPUStartsWith(Path, State)) then
        Result := True
      else if (Path = '') and IsAdminInstallMode then
        Result := True;   // proces innego użytkownika bez dostępnej ścieżki
      if Result then
      begin
        Log('TeacherPlay: działa proces ' + Path);
        Exit;
      end;
    end;
  except
    Log('TeacherPlay: WMI niedostępne – bez sprawdzania działającego programu');
  end;
end;

// ---------------------------------------------------------------------------
// Formularz
// ---------------------------------------------------------------------------

function TPUFormatMB(const Bytes: Int64): String;
var
  Tenths: Int64;
begin
  Tenths := (Bytes * 10 + 524288) div 1048576;
  if (Tenths = 0) and (Bytes > 0) then Tenths := 1;
  Result := IntToStr(Tenths div 10) + CustomMessage('UninDecimalSep') + IntToStr(Tenths mod 10);
end;

function TPUAddLabel(Form: TSetupForm; const Caption: String; Left, Top, Width: Integer): TNewStaticText;
begin
  Result := TNewStaticText.Create(Form);
  Result.Parent := Form;
  Result.AutoSize := False;
  Result.WordWrap := True;
  Result.Left := Left;
  Result.Top := Top;
  Result.Width := Width;
  Result.Caption := Caption;
  Result.AdjustHeight();
end;

function TPUShowForm(): Boolean;
var
  Form: TSetupForm;
  Lbl: TNewStaticText;
  AudioBox, ConfigBox: TNewCheckBox;
  BackBtn, OkBtn, CancelBtn: TNewButton;
  Bevel: TBevel;
  Margin, Indent, W, Y, BtnW, BtnH: Integer;
  KeepDir: String;
begin
  Margin := ScaleX(16);
  Indent := ScaleX(20);
  BtnH := ScaleY(23);
  // Wysokość trzeba podać od razu (Inno 6.6+); z zapasem na dłuższe języki.
  if TPUSharedData then
    Form := CreateCustomForm(ScaleX(500), ScaleY(390), False, True)
  else
    Form := CreateCustomForm(ScaleX(500), ScaleY(340), False, True);
  try
    Form.Caption := FmtMessage(SetupMessage(msgUninstallAppFullTitle), ['{#AppName}']);
    W := Form.ClientWidth - 2 * Margin;
    Y := ScaleY(14);

    Lbl := TPUAddLabel(Form, FmtMessage(CustomMessage('UninFormTitle'), ['{#AppName}']), Margin, Y, W);
    Lbl.Font.Style := [fsBold];
    Lbl.AdjustHeight();
    Y := Lbl.Top + Lbl.Height + ScaleY(8);

    Lbl := TPUAddLabel(Form, CustomMessage('UninFormIntro'), Margin, Y, W);
    Y := Lbl.Top + Lbl.Height + ScaleY(14);

    AudioBox := TNewCheckBox.Create(Form);
    AudioBox.Parent := Form;
    AudioBox.Left := Margin;
    AudioBox.Top := Y;
    AudioBox.Width := W;
    AudioBox.Height := ScaleY(17);
    AudioBox.Caption := CustomMessage('UninAudio');
    AudioBox.Checked := TPUDeleteAudio;
    Y := AudioBox.Top + AudioBox.Height + ScaleY(2);
    // (Linia w [Code] nie może zaczynać się od „[” – Inno bierze ją za sekcję.)
    if IsAdminInstallMode then
      KeepDir := CustomMessage('UninAudioInfoAll')
    else
      KeepDir := CustomMessage('UninAudioInfo');
    KeepDir := FmtMessage(KeepDir, [IntToStr(TPUAudioFiles), TPUFormatMB(TPUAudioBytes)]);
    Lbl := TPUAddLabel(Form, KeepDir, Margin + Indent, Y, W - Indent);
    Y := Lbl.Top + Lbl.Height + ScaleY(12);

    ConfigBox := TNewCheckBox.Create(Form);
    ConfigBox.Parent := Form;
    ConfigBox.Left := Margin;
    ConfigBox.Top := Y;
    ConfigBox.Width := W;
    ConfigBox.Height := ScaleY(17);
    if IsAdminInstallMode then
      ConfigBox.Caption := CustomMessage('UninConfigAll')
    else
      ConfigBox.Caption := CustomMessage('UninConfig');
    ConfigBox.Checked := TPUDeleteConfig;
    Y := ConfigBox.Top + ConfigBox.Height + ScaleY(2);
    Lbl := TPUAddLabel(Form, CustomMessage('UninConfigInfo'), Margin + Indent, Y, W - Indent);
    Y := Lbl.Top + Lbl.Height + ScaleY(14);

    if IsAdminInstallMode then
      KeepDir := '%APPDATA%\{#AppName}'
    else
      KeepDir := ExpandConstant('{userappdata}\{#AppName}');
    Lbl := TPUAddLabel(Form, FmtMessage(CustomMessage('UninKeepNote'), [KeepDir]), Margin, Y, W);
    Y := Lbl.Top + Lbl.Height + ScaleY(8);
    if TPUSharedData then
      Lbl := TPUAddLabel(Form, CustomMessage('UninSharedNote'), Margin, Y, W);

    BackBtn := TNewButton.Create(Form);
    BackBtn.Parent := Form;
    BackBtn.Caption := SetupMessage(msgButtonBack);
    BackBtn.Enabled := False;     // pierwsza (jedyna) strona deinstalatora

    OkBtn := TNewButton.Create(Form);
    OkBtn.Parent := Form;
    OkBtn.Caption := CustomMessage('UninButton');
    OkBtn.ModalResult := mrOk;
    OkBtn.Default := True;

    CancelBtn := TNewButton.Create(Form);
    CancelBtn.Parent := Form;
    CancelBtn.Caption := SetupMessage(msgButtonCancel);
    CancelBtn.ModalResult := mrCancel;
    CancelBtn.Cancel := True;

    BtnW := Form.CalculateButtonWidth([BackBtn.Caption, OkBtn.Caption, CancelBtn.Caption]);
    CancelBtn.Width := BtnW;
    OkBtn.Width := BtnW;
    BackBtn.Width := BtnW;
    CancelBtn.Height := BtnH;
    OkBtn.Height := BtnH;
    BackBtn.Height := BtnH;
    CancelBtn.Top := Form.ClientHeight - BtnH - ScaleY(12);
    OkBtn.Top := CancelBtn.Top;
    BackBtn.Top := CancelBtn.Top;
    CancelBtn.Left := Form.ClientWidth - Margin - BtnW;
    OkBtn.Left := CancelBtn.Left - ScaleX(10) - BtnW;
    BackBtn.Left := OkBtn.Left - BtnW;

    Bevel := TBevel.Create(Form);
    Bevel.Parent := Form;
    Bevel.Shape := bsTopLine;
    Bevel.Left := 0;
    Bevel.Width := Form.ClientWidth;
    Bevel.Top := CancelBtn.Top - ScaleY(12);
    Bevel.Height := ScaleY(2);

    Form.ActiveControl := OkBtn;
    Result := Form.ShowModal() = mrOk;
    if Result then
    begin
      TPUDeleteAudio := AudioBox.Checked;
      TPUDeleteConfig := ConfigBox.Checked;
    end;
  finally
    Form.Free();
  end;
end;

<event('InitializeUninstall')>
function TPUInitializeUninstall(): Boolean;
var
  I, Answer: Integer;
begin
  Result := True;
  TPUCollectLocations();

  // Domyślnie oba pola zaznaczone; /KEEPAUDIO i /KEEPCONFIG je wyłączają.
  // Przy danych wspólnych z inną instalacją – domyślnie odznaczone.
  TPUDeleteAudio := not TPUHasParam('/KEEPAUDIO') and not TPUSharedData;
  TPUDeleteConfig := not TPUHasParam('/KEEPCONFIG') and not TPUSharedData;

  while TPUAppRunning() do
  begin
    if UninstallSilent then
    begin
      Log('TeacherPlay: program działa – tryb cichy, kontynuacja');
      Break;
    end;
    Answer := MsgBox(CustomMessage('UninAppRunning'), mbError, MB_ABORTRETRYIGNORE);
    if Answer = IDABORT then
    begin
      Result := False;
      Exit;
    end;
    if Answer = IDIGNORE then Break;
  end;

  TPUAudioFiles := 0;
  TPUAudioBytes := 0;
  for I := 0 to GetArrayLength(TPURoaming) - 1 do
    TPUCountFiles(TPURoaming[I] + '\{#AppName}\library', TPUAudioFiles, TPUAudioBytes);
  Log('TeacherPlay: biblioteka nagrań: plików ' + IntToStr(TPUAudioFiles) +
      ', bajtów ' + IntToStr(TPUAudioBytes));

  if not UninstallSilent then
    Result := TPUShowForm();

  if Result then
  begin
    if TPUDeleteAudio then
      Log('TeacherPlay: pliki dźwiękowe: usuwane')
    else
      Log('TeacherPlay: pliki dźwiękowe: zostają');
    if TPUDeleteConfig then
      Log('TeacherPlay: ustawienia i playlisty: usuwane')
    else
      Log('TeacherPlay: ustawienia i playlisty: zostają');
  end;
end;

// ---------------------------------------------------------------------------
// Usuwanie
// ---------------------------------------------------------------------------

// Znane pliki stanu launchera/aktualizacji w katalogu Dir (PROGRESS.md,
// Faza 5): current.json, current.lock, current.json.corrupt,
// current.json.tmp-*, update.lock, versions\ (w tym *.tmp i *.trash-*).
// Early = przed usunięciem plików przez Inno: bez wersji z [Files]
// (versions\{#AppVersion}) – tę usuwa Inno ze swoją obsługą plików w użyciu.
procedure TPUCleanStateDir(const Dir: String; const Early: Boolean);
var
  FindRec: TFindRec;
  Names: TArrayOfString;
  I: Integer;
begin
  if not TPUIsRealDir(Dir) then Exit;
  SetArrayLength(Names, 0);
  TPUAppend(Names, 'current.json');
  TPUAppend(Names, 'current.lock');
  TPUAppend(Names, 'current.json.corrupt');
  TPUAppend(Names, 'update.lock');
  if FindFirst(Dir + '\current.json.tmp-*', FindRec) then
  try
    repeat
      TPUAppend(Names, FindRec.Name);
    until not FindNext(FindRec);
  finally
    FindClose(FindRec);
  end;
  if not Early then
    TPUAppend(Names, 'versions')
  else if TPUIsRealDir(Dir + '\versions') and FindFirst(Dir + '\versions\*', FindRec) then
  try
    repeat
      if (FindRec.Name <> '.') and (FindRec.Name <> '..') and
         (CompareText(FindRec.Name, '{#AppVersion}') <> 0) then
        TPUAppend(Names, 'versions\' + FindRec.Name);
    until not FindNext(FindRec);
  finally
    FindClose(FindRec);
  end;
  for I := 0 to GetArrayLength(Names) - 1 do
    TPUDeleteTree(Dir + '\' + Names[I]);
end;

// Katalog instalacji i katalog stanu. Katalog instalacji może być dowolny
// (np. D:\), więc usuwane są w nim tylko znane nazwy.
procedure TPUDeleteStateFiles(const Early: Boolean);
var
  App: String;
begin
  App := ExpandConstant('{app}');
  TPUCleanStateDir(App, Early);
  if IsAdminInstallMode then
    TPUCleanStateDir(ExpandConstant('{commonappdata}\{#AppName}'), Early);
  if Early then Exit;
  if TPUIsRealDir(App) then
  begin
    TPUDeleteTree(App + '\{#LauncherExe}');
    TPUDeleteTree(App + '\launcher.json');
    // Zasady komputera „dla wszystkich” (pinned od administratora, tp_launcher::policy).
    TPUDeleteTree(App + '\policy.json');
    TPUDeleteTree(App + '\LICENSE.txt');
    TPUDeleteTree(App + '\THIRD-PARTY-NOTICES.txt');
    TPUDeleteTree(App + '\LICENSE-graphics.txt');
  end;
  // Dla wszystkich: %ProgramData%\TeacherPlay to wyłącznie nasz katalog.
  if IsAdminInstallMode then
    TPUDeleteTree(ExpandConstant('{commonappdata}\{#AppName}'));
end;

// Czy wolno zapisać README.txt w bibliotece profilu Root (katalog Roaming,
// bez \TeacherPlay) – P2-W2. W trybie „dla wszystkich” tylko w profilu
// użytkownika, który odinstalowuje: w cudzym profilu właściciel mógłby
// w trakcie zapisu podmienić katalog library na dowiązanie i skierować zapis
// administratora w dowolne miejsce. Per-user: zawsze (własny profil).
function TPUReadmeAllowed(const Root: String; AdminMode: Boolean): Boolean;
begin
  Result := (not AdminMode) or (TPUNorm(Root) = TPUNorm(ExpandConstant('{userappdata}')));
end;

// Treść README.txt: zapis do pliku tymczasowego Tmp (już utworzonego) i podmiana
// MoveFileEx na Dst.
procedure TPUWriteReadmeFile(const Tmp, Dst: String);
var
  Lines: TArrayOfString;
begin
  SetArrayLength(Lines, 9);
  Lines[0] := CustomMessage('UninReadmeTitle');
  Lines[1] := '';
  Lines[2] := FmtMessage(CustomMessage('UninReadme1'), [GetDateTimeString('yyyy/mm/dd', '-', ':')]);
  Lines[3] := '';
  Lines[4] := CustomMessage('UninReadme2');
  Lines[5] := '';
  Lines[6] := CustomMessage('UninReadme3');
  Lines[7] := '';
  Lines[8] := CustomMessage('UninReadme4');
  if not SaveStringsToUTF8File(Tmp, Lines, False) then
  begin
    Log('TeacherPlay: nie można zapisać ' + Tmp);
    DeleteFile(Tmp);
    Exit;
  end;
  if MoveFileEx(Tmp, Dst, MOVEFILE_REPLACE_EXISTING or MOVEFILE_WRITE_THROUGH) then
    Log('TeacherPlay: zapisano ' + Dst)
  else
  begin
    Log('TeacherPlay: nie można zapisać ' + Dst);
    DeleteFile(Tmp);
  end;
end;

// Zostawiona biblioteka po usunięciu ustawień: README.txt o pochodzeniu
// plików. Katalog library przypięty uchwytem bez FILE_SHARE_DELETE (do końca
// zapisu nie da się go przemianować ani podmienić na dowiązanie), plik
// tymczasowy o losowej nazwie tworzony z CREATE_NEW (nie mógł być wcześniej
// podłożony), potem MoveFileEx na README.txt. Bez uchwytu – bez zapisu (log).
procedure TPUWriteLibraryReadme(const LibDir: String);
var
  Tmp, Dst: String;
  H, F, I: LongInt;
begin
  if not TPUIsRealDir(LibDir) then Exit;
  H := TPUCreateFile(LibDir, TPU_FILE_LIST_DIRECTORY or TPU_FILE_READ_ATTRIBUTES,
    TPU_SHARE_READ_WRITE, 0, TPU_OPEN_EXISTING,
    TPU_FLAG_BACKUP_SEMANTICS or TPU_FLAG_OPEN_REPARSE_POINT, 0);
  if H = -1 then
  begin
    Log('TeacherPlay: nie można zablokować katalogu – README.txt nie zapisany: ' + LibDir);
    Exit;
  end;
  try
    // Po przypięciu: nadal zwykły katalog (nie dowiązanie podłożone przed otwarciem).
    if not TPUIsRealDir(LibDir) then
    begin
      Log('TeacherPlay: ' + LibDir + ' nie jest zwykłym katalogiem – README.txt nie zapisany');
      Exit;
    end;
    Dst := LibDir + '\README.txt';
    Tmp := '';
    for I := 1 to 10 do
    begin
      Tmp := Dst + '.tmp-uninstall-' + GetDateTimeString('hhnnsszzz', #0, #0) + '-' +
        IntToStr(Random(1000000));
      F := TPUCreateFile(Tmp, TPU_GENERIC_WRITE, 0, 0, TPU_CREATE_NEW,
        TPU_FLAG_OPEN_REPARSE_POINT, 0);
      if F <> -1 then
      begin
        TPUCloseHandle(F);
        Break;
      end;
      Tmp := '';
    end;
    if Tmp = '' then
    begin
      Log('TeacherPlay: nie można utworzyć pliku tymczasowego w ' + LibDir);
      Exit;
    end;
    TPUWriteReadmeFile(Tmp, Dst);
  finally
    TPUCloseHandle(H);
  end;
end;

// %APPDATA%\TeacherPlay jednego profilu według wyboru.
procedure TPUDeleteUserData(const Root: String);
var
  Data, Lib: String;
  FindRec: TFindRec;
  Names: TArrayOfString;
  I, Files: Integer;
  Bytes: Int64;
begin
  Data := Root + '\{#AppName}';
  if not TPUExists(Data) then Exit;
  if TPUIsReparse(Data) then
  begin
    // Dane przeniesione dowiązaniem – nie wchodzimy do celu.
    if TPUDeleteAudio and TPUDeleteConfig then
      TPUDeleteTree(Data)       // usuwa tylko dowiązanie
    else
      Log('TeacherPlay: ' + Data + ' jest dowiązaniem – bez zmian');
    Exit;
  end;
  Lib := Data + '\library';

  if TPUDeleteAudio and TPUDeleteConfig then
    TPUDeleteTree(Data)
  else if TPUDeleteConfig then
  begin
    // Zostaje wyłącznie library\ (jeśli ma pliki) z README.txt.
    Files := 0;
    Bytes := 0;
    TPUCountFiles(Lib, Files, Bytes);
    if (Files = 0) and not TPUIsReparse(Lib) then
    begin
      TPUDeleteTree(Data);
      Exit;
    end;
    SetArrayLength(Names, 0);
    if FindFirst(Data + '\*', FindRec) then
    try
      repeat
        if (FindRec.Name <> '.') and (FindRec.Name <> '..') and
           (CompareText(FindRec.Name, 'library') <> 0) then
          TPUAppend(Names, FindRec.Name);
      until not FindNext(FindRec);
    finally
      FindClose(FindRec);
    end;
    for I := 0 to GetArrayLength(Names) - 1 do
      TPUDeleteTree(Data + '\' + Names[I]);
    if TPUReadmeAllowed(Root, IsAdminInstallMode) then
      TPUWriteLibraryReadme(Lib)
    else
      Log('TeacherPlay: profil innego użytkownika – README.txt nie zapisany (P2-W2): ' + Lib);
  end
  else if TPUDeleteAudio then
  begin
    // Zostają baza, ustawienia, snapshots\ i logs\.
    TPUDeleteTree(Lib);
    TPUDeleteTree(Data + '\cache');
  end;
end;

procedure TPUDeleteLocalAndTemp();
var
  I, J: Integer;
  Found: TArrayOfString;
begin
  for I := 0 to GetArrayLength(TPULocal) - 1 do
    TPUDeleteTree(TPULocal[I] + '\{#AppName}');
  for I := 0 to GetArrayLength(TPUTemp) - 1 do
  begin
    SetArrayLength(Found, 0);
    TPUListOurTemp(TPUTemp[I], Found);
    for J := 0 to GetArrayLength(Found) - 1 do
      TPUDeleteTree(Found[J]);
  end;
end;

// Cel skrótu ('' gdy nie da się odczytać).
function TPUShortcutTarget(const Lnk: String): String;
var
  Shell, Link: Variant;
begin
  Result := '';
  try
    Shell := CreateOleObject('WScript.Shell');
    Link := Shell.CreateShortcut(Lnk);
    Result := Link.TargetPath;
  except
    Result := '';
  end;
end;

// Skrót jest nasz, gdy wskazuje launcher tej instalacji albo nieistniejący
// TeacherPlay.exe (32-bitowy deinstalator może widzieć „Program Files (x86)”).
// Skrót do innej, istniejącej instalacji (np. per-user) zostaje.
function TPUIsOurShortcut(const Lnk: String): Boolean;
var
  Target, Dir, App, AppX86: String;
begin
  Target := TPUShortcutTarget(Lnk);
  if Target = '' then
  begin
    Log('TeacherPlay: nie można odczytać celu skrótu ' + Lnk + ' – usuwany');
    Result := True;
    Exit;
  end;
  if CompareText(ExtractFileName(Target), '{#LauncherExe}') <> 0 then
  begin
    Log('TeacherPlay: skrót ' + Lnk + ' wskazuje inny program (' + Target + ') – zostaje');
    Result := False;
    Exit;
  end;
  Dir := TPUNorm(ExtractFileDir(Target));
  App := TPUNorm(ExpandConstant('{app}'));
  AppX86 := App;
  StringChangeEx(AppX86, TPUNorm(ExpandConstant('{commonpf64}')), TPUNorm(ExpandConstant('{commonpf32}')), True);
  if (Dir = App) or (Dir = AppX86) then
    Result := True
  else
    Result := not FileExists(Target);
  if not Result then
    Log('TeacherPlay: skrót ' + Lnk + ' wskazuje inną instalację (' + Target + ') – zostaje');
end;

procedure TPUDeleteShortcut(const Lnk: String);
begin
  if not FileExists(Lnk) then Exit;
  if not TPUIsOurShortcut(Lnk) then Exit;
  TPUAppend(TPUShortcuts, Lnk);
  if not TPUDeleteFileRobust(Lnk) then TPULeave(Lnk);
end;

procedure TPUDeleteShortcuts();
begin
  SetArrayLength(TPUShortcuts, 0);
  TPUDeleteShortcut(ExpandConstant('{userdesktop}\{#AppName}.lnk'));
  TPUDeleteShortcut(ExpandConstant('{userprograms}\{#AppName}.lnk'));
  if IsAdminInstallMode then
  begin
    TPUDeleteShortcut(ExpandConstant('{commondesktop}\{#AppName}.lnk'));
    TPUDeleteShortcut(ExpandConstant('{commonprograms}\{#AppName}.lnk'));
  end;
end;

// ---------------------------------------------------------------------------
// Lista skoków Windows (P2-D1, docs\review-faza7.md)
// ---------------------------------------------------------------------------
// Okna wyboru pliku dopisują pliki do listy skoków aplikacji o AppUserModelID
// {#AppUserModelID}: Recent\AutomaticDestinations\{#JumpListAppIdHash}.automaticDestinations-ms
// (oraz ewentualnie CustomDestinations\{#JumpListAppIdHash}.customDestinations-ms) w Roaming
// każdego obsługiwanego profilu. Nazwa = skrót AppID (TeacherPlay.iss, JumpListAppIdHash).
// Ścieżka leży w profilu użytkownika (może ją zmieniać), więc jak w TPUDeleteTreeInner:
// katalog z plikiem jest przypięty uchwytem bez FILE_SHARE_DELETE (on i jego przodkowie nie
// dadzą się przemianować ani podmienić), po przypięciu każdy element ścieżki od Root w dół
// musi być zwykłym katalogiem (nie dowiązaniem); usuwany jest wyłącznie plik o tej jednej
// nazwie (dowiązanie plikowe – samo dowiązanie), katalog o tej nazwie zostaje.

function TPUJumpListSub(const Custom: Boolean): String;
begin
  if Custom then
    Result := 'Microsoft\Windows\Recent\CustomDestinations'
  else
    Result := 'Microsoft\Windows\Recent\AutomaticDestinations';
end;

function TPUJumpListName(const Custom: Boolean): String;
begin
  if Custom then
    Result := '{#JumpListAppIdHash}.customDestinations-ms'
  else
    Result := '{#JumpListAppIdHash}.automaticDestinations-ms';
end;

// Czy listę skoków wolno usunąć: przy deinstalacji per-user, gdy na komputerze jest
// też instalacja „dla wszystkich”, lista (ten sam AppUserModelID) należy także do niej.
function TPUJumpListsAllowed(): Boolean;
begin
  Result := IsAdminInstallMode or not TPUSharedData;
end;

// Elementy Sub (oddzielone '\') pod Root to zwykłe katalogi (bez dowiązań).
function TPUChainIsReal(const Root, Sub: String): Boolean;
var
  Rest, Cur: String;
  P: Integer;
begin
  Result := False;
  Cur := Root;
  Rest := Sub;
  while Rest <> '' do
  begin
    P := Pos('\', Rest);
    if P = 0 then
    begin
      Cur := Cur + '\' + Rest;
      Rest := '';
    end
    else
    begin
      Cur := Cur + '\' + Copy(Rest, 1, P - 1);
      Rest := Copy(Rest, P + 1, Length(Rest));
    end;
    if not TPUIsRealDir(Cur) then Exit;
  end;
  Result := True;
end;

// Usuwa Root\Sub\Name (Root = katalog Roaming profilu).
procedure TPUDeleteJumpListFile(const Root, Sub, Name: String);
var
  Dir, Target: String;
  H, A: LongInt;
begin
  Dir := Root + '\' + Sub;
  Target := Dir + '\' + Name;
  if not TPUExists(Target) then Exit;
  if not TPUSafeTarget(Dir) then
  begin
    Log('TeacherPlay: odmowa usunięcia listy skoków (ścieżka ogólna): ' + Target);
    Exit;
  end;
  H := TPUCreateFile(Dir, TPU_FILE_LIST_DIRECTORY or TPU_FILE_READ_ATTRIBUTES,
    TPU_SHARE_READ_WRITE, 0, TPU_OPEN_EXISTING,
    TPU_FLAG_BACKUP_SEMANTICS or TPU_FLAG_OPEN_REPARSE_POINT, 0);
  if H = -1 then
  begin
    Log('TeacherPlay: nie można zablokować katalogu (błąd ' + IntToStr(DLLGetLastError) +
      ') – lista skoków zostaje: ' + Target);
    Exit;
  end;
  try
    if not TPUChainIsReal(Root, Sub) then
    begin
      Log('TeacherPlay: dowiązanie w ścieżce listy skoków – bez zmian: ' + Target);
      Exit;
    end;
    A := TPUGetFileAttributes(Target);
    if A = -1 then Exit;
    if (A and TPU_ATTR_DIRECTORY) <> 0 then
    begin
      Log('TeacherPlay: ' + Target + ' jest katalogiem – bez zmian');
      Exit;
    end;
    if TPUDeleteFileRobust(Target) then
      Log('TeacherPlay: usunięto listę skoków: ' + Target)
    else
      TPULeave(Target);
  finally
    TPUCloseHandle(H);
  end;
end;

procedure TPUDeleteJumpLists();
var
  I: Integer;
begin
  if not TPUJumpListsAllowed() then
  begin
    Log('TeacherPlay: jest też instalacja „dla wszystkich” – lista skoków zostaje');
    Exit;
  end;
  for I := 0 to GetArrayLength(TPURoaming) - 1 do
  begin
    TPUDeleteJumpListFile(TPURoaming[I], TPUJumpListSub(False), TPUJumpListName(False));
    TPUDeleteJumpListFile(TPURoaming[I], TPUJumpListSub(True), TPUJumpListName(True));
  end;
end;

// Skojarzenia plików i „Otwórz za pomocą” w gałęzi Classes.
procedure TPUDeleteClasses(const RootKey: Integer; const Prefix: String);
var
  Names, Values: TArrayOfString;
  Exts: TArrayOfString;
  I, J: Integer;
  Key: String;
begin
  if RegGetSubkeyNames(RootKey, Prefix + 'Software\Classes', Names) then
    for I := 0 to GetArrayLength(Names) - 1 do
      if TPUStartsWith(Names[I], 'TeacherPlay.') then
        RegDeleteKeyIncludingSubkeys(RootKey, Prefix + 'Software\Classes\' + Names[I]);
  RegDeleteKeyIncludingSubkeys(RootKey, Prefix + 'Software\Classes\Applications\{#LauncherExe}');
  RegDeleteKeyIncludingSubkeys(RootKey, Prefix + 'Software\Classes\Applications\{#AppExe}');
  SetArrayLength(Exts, 0);
  TPUAppend(Exts, '.mp3'); TPUAppend(Exts, '.wav'); TPUAppend(Exts, '.flac');
  TPUAppend(Exts, '.ogg'); TPUAppend(Exts, '.oga'); TPUAppend(Exts, '.opus');
  TPUAppend(Exts, '.m4a'); TPUAppend(Exts, '.aac'); TPUAppend(Exts, '.wma');
  TPUAppend(Exts, '.tpplaylist');
  for I := 0 to GetArrayLength(Exts) - 1 do
  begin
    Key := Prefix + 'Software\Classes\' + Exts[I] + '\OpenWithProgids';
    if RegGetValueNames(RootKey, Key, Values) then
      for J := 0 to GetArrayLength(Values) - 1 do
        if TPUStartsWith(Values[J], 'TeacherPlay.') then
          RegDeleteValue(RootKey, Key, Values[J]);
  end;
end;

procedure TPUDeleteRegistry();
var
  I: Integer;
begin
  // HKA\Software\TeacherPlay (wartość Language i ewentualne inne).
  if IsAdminInstallMode then
  begin
    RegDeleteKeyIncludingSubkeys(HKLM64, 'Software\{#AppName}');
    TPUDeleteClasses(HKLM64, '');
  end;
  for I := 0 to GetArrayLength(TPUHives) - 1 do
    if TPUHives[I] = '' then
    begin
      RegDeleteKeyIncludingSubkeys(HKCU, 'Software\{#AppName}');
      TPUDeleteClasses(HKCU, '');
    end
    else
    begin
      RegDeleteKeyIncludingSubkeys(HKU, TPUHives[I] + '\Software\{#AppName}');
      TPUDeleteClasses(HKU, TPUHives[I] + '\');
    end;
end;

// ---------------------------------------------------------------------------
// Kontrola końcowa: wszystko, co powinno zniknąć, a zostało – do logu.
// ---------------------------------------------------------------------------

procedure TPUCheckGone(const Path: String; var Count, Limit: Integer);
begin
  if TPUExists(Path) then
  begin
    Count := Count + 1;
    TPULogTree(Path, Limit);
  end;
end;

procedure TPUVerify();
var
  Count, Limit, I, J: Integer;
  App, Data: String;
  FindRec: TFindRec;
  Found: TArrayOfString;
begin
  Count := 0;
  Limit := 200;
  App := ExpandConstant('{app}');
  // Katalog instalacji: dopuszczalne tylko pliki deinstalatora (usuwa je Inno
  // na samym końcu).
  if TPUIsRealDir(App) and FindFirst(App + '\*', FindRec) then
  try
    repeat
      if (FindRec.Name <> '.') and (FindRec.Name <> '..') and
         not TPUStartsWith(FindRec.Name, 'unins') then
        TPUCheckGone(App + '\' + FindRec.Name, Count, Limit);
    until not FindNext(FindRec);
  finally
    FindClose(FindRec);
  end;
  if IsAdminInstallMode then
    TPUCheckGone(ExpandConstant('{commonappdata}\{#AppName}'), Count, Limit);

  for I := 0 to GetArrayLength(TPURoaming) - 1 do
  begin
    Data := TPURoaming[I] + '\{#AppName}';
    if TPUDeleteAudio and TPUDeleteConfig then
      TPUCheckGone(Data, Count, Limit)
    else if TPUDeleteConfig and TPUIsRealDir(Data) then
    begin
      if FindFirst(Data + '\*', FindRec) then
      try
        repeat
          if (FindRec.Name <> '.') and (FindRec.Name <> '..') and
             (CompareText(FindRec.Name, 'library') <> 0) then
            TPUCheckGone(Data + '\' + FindRec.Name, Count, Limit);
        until not FindNext(FindRec);
      finally
        FindClose(FindRec);
      end;
    end
    else if TPUDeleteAudio and TPUIsRealDir(Data) then
    begin
      TPUCheckGone(Data + '\library', Count, Limit);
      TPUCheckGone(Data + '\cache', Count, Limit);
    end;
  end;

  for I := 0 to GetArrayLength(TPULocal) - 1 do
    TPUCheckGone(TPULocal[I] + '\{#AppName}', Count, Limit);
  for I := 0 to GetArrayLength(TPUTemp) - 1 do
  begin
    SetArrayLength(Found, 0);
    TPUListOurTemp(TPUTemp[I], Found);
    for J := 0 to GetArrayLength(Found) - 1 do
      TPUCheckGone(Found[J], Count, Limit);
  end;
  for I := 0 to GetArrayLength(TPUShortcuts) - 1 do
    TPUCheckGone(TPUShortcuts[I], Count, Limit);
  if TPUJumpListsAllowed() then
    for I := 0 to GetArrayLength(TPURoaming) - 1 do
    begin
      TPUCheckGone(TPURoaming[I] + '\' + TPUJumpListSub(False) + '\' + TPUJumpListName(False), Count, Limit);
      TPUCheckGone(TPURoaming[I] + '\' + TPUJumpListSub(True) + '\' + TPUJumpListName(True), Count, Limit);
    end;

  if IsAdminInstallMode and RegKeyExists(HKLM64, 'Software\{#AppName}') then
  begin
    Count := Count + 1;
    Log('TeacherPlay: POZOSTAŁO w rejestrze: HKLM\Software\{#AppName}');
  end;
  for I := 0 to GetArrayLength(TPUHives) - 1 do
    if (TPUHives[I] = '') and RegKeyExists(HKCU, 'Software\{#AppName}') then
    begin
      Count := Count + 1;
      Log('TeacherPlay: POZOSTAŁO w rejestrze: HKCU\Software\{#AppName}');
    end
    else if (TPUHives[I] <> '') and RegKeyExists(HKU, TPUHives[I] + '\Software\{#AppName}') then
    begin
      Count := Count + 1;
      Log('TeacherPlay: POZOSTAŁO w rejestrze: HKU\' + TPUHives[I] + '\Software\{#AppName}');
    end;

  if Count = 0 then
    Log('TeacherPlay: kontrola końcowa – nic nie zostało (poza wybranymi danymi i plikami deinstalatora)')
  else
    Log('TeacherPlay: kontrola końcowa – pozostało elementów: ' + IntToStr(Count));
end;

<event('CurUninstallStepChanged')>
procedure TPUCurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  I: Integer;
begin
  case CurUninstallStep of
    usUninstall:
      // Pierwsza próba, żeby Inno mogło potem usunąć pusty katalog instalacji.
      TPUDeleteStateFiles(True);
    usPostUninstall:
      begin
        TPUDeleteStateFiles(False);
        for I := 0 to GetArrayLength(TPURoaming) - 1 do
          TPUDeleteUserData(TPURoaming[I]);
        TPUDeleteLocalAndTemp();
        TPUDeleteShortcuts();
        TPUDeleteJumpLists();
        TPUDeleteRegistry();
        RemoveDir(ExpandConstant('{app}'));   // tylko jeśli pusty
        TPUSHChangeNotify(TPU_SHCNE_ASSOCCHANGED, TPU_SHCNF_IDLIST, 0, 0);
        TPUVerify();
      end;
  end;
end;
