// ============================================================================
// Katalog stanu launchera: current.json, launcher.json, zabezpieczenie
// %ProgramData%\TeacherPlay (docs\review-faza7.md: W1, W2, D4).
// Licencja: GPL-3.0-or-later.
//
// Przebieg:
//   PrepareToInstall (tylko „Dla wszystkich”, przed kopiowaniem plików):
//     1. %ProgramData%\TeacherPlay, versions\ i versions\<wersja>\ muszą być
//        zwykłymi katalogami: dowiązanie (junction, symlink) jest usuwane (samo
//        dowiązanie, nigdy zawartość celu), plik o tej nazwie – usuwany, brak –
//        katalog jest tworzony.
//     2. Każdy z trzech katalogów zostaje otwarty bez FILE_SHARE_DELETE do
//        końca instalacji: nikt nie przemianuje ani nie podmieni go (ani
//        katalogów nad nim) na dowiązanie, zanim instalator jako administrator
//        zapisze program, current.json i current.lock (W2).
//     3. Uprawnienia (icacls, bez /T): właściciel Administratorzy, DACL
//        odziedziczony z %ProgramData% plus dla Users:
//          TeacherPlay\  – sam katalog: lista, tworzenie plików i podkatalogów
//                          (bez usuwania i zmiany nazwy); pliki bezpośrednio
//                          w nim (current.json, *.lock): modyfikacja;
//          versions\     – sam katalog jak wyżej; wszystko w środku:
//                          modyfikacja (tp-update bez UAC – decyzja autora).
//        Dawny wpis users-modify (OI)(CI) z Fazy 6 dawał prawo DELETE do samego
//        katalogu TeacherPlay – użytkownik mógł go przemianować i założyć w jego
//        miejscu junction. Właściciel = Administratorzy także wtedy, gdy katalog
//        założył wcześniej zwykły użytkownik (ProgramData na to pozwala).
//     Niepowodzenie = instalacja przerwana komunikatem StateDirUnsafe.
//   ssPostInstall:
//     4. current.json (reguły bez zmian z Fazy 6) zapisywany pod blokadą
//        current.lock – ta sama blokada co launcher i tp-update (LockFile na
//        całym zakresie = File::try_lock w Rust), najwyżej 10 s czekania; po
//        limicie zapis bez blokady + wpis w logu (D4).
//     5. „Dla wszystkich”: {app}\launcher.json = {"scope":"all-users",
//        "min_version":"<próg>"} – launcher nie uruchomi starszej wersji
//        podłożonej do versions\ (W1). Plik leży w Program Files (zapis tylko
//        dla administratorów). Próg tylko z zaufanych danych i nigdy nie spada
//        (P2-W3, opis przy TPSComputeFloor); wersja niższa niż dotychczasowy
//        próg – instalacja przerwana w PrepareToInstall (FloorDowngrade).
//     6. Zwolnienie uchwytów z p. 2.
//
// Zapisy atomowe: plik tymczasowy o nieprzewidywalnej nazwie (nie istniał
// wcześniej, więc nie jest podłożonym dowiązaniem) + MoveFileEx
// (REPLACE_EXISTING | WRITE_THROUGH; zastępuje samo dowiązanie, nie cel).
// ============================================================================
[Code]
const
  TPS_GENERIC_READ = $80000000;
  TPS_GENERIC_WRITE = $40000000;
  TPS_FILE_LIST_DIRECTORY = $1;
  TPS_FILE_READ_ATTRIBUTES = $80;
  TPS_SHARE_READ_WRITE = $3;           // bez FILE_SHARE_DELETE
  TPS_SHARE_ALL = $7;
  TPS_OPEN_EXISTING = 3;
  TPS_OPEN_ALWAYS = 4;
  TPS_FLAG_BACKUP_SEMANTICS = $02000000;
  TPS_FLAG_OPEN_REPARSE_POINT = $00200000;
  TPS_ATTR_DIRECTORY = $10;
  TPS_ATTR_REPARSE = $400;
  TPS_LOCK_TIMEOUT_MS = 10000;
  TPS_SID_USERS = '*S-1-5-32-545';
  TPS_SID_ADMINS = '*S-1-5-32-544';
  // Sam katalog: RX + tworzenie plików (WD) i podkatalogów (AD), bez DELETE.
  TPS_DIR_SELF_RIGHTS = '(RD,X,RA,REA,RC,S,WD,AD)';

var
  LastMoveError: Integer;
  // Uchwyty katalogów otwartych bez FILE_SHARE_DELETE (p. 2).
  TPSPins: array of LongInt;
  // Uchwyt current.lock z blokadą (0 = brak).
  TPSLockHandle: LongInt;

function TPSCreateFile(lpFileName: String; dwDesiredAccess, dwShareMode, lpSecurityAttributes,
  dwCreationDisposition, dwFlagsAndAttributes, hTemplateFile: DWORD): LongInt;
  external 'CreateFileW@kernel32.dll stdcall';
function TPSCloseHandle(hObject: LongInt): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';
function TPSGetFileAttributes(lpFileName: String): LongInt;
  external 'GetFileAttributesW@kernel32.dll stdcall';
function TPSLockFile(hFile: LongInt; OffLow, OffHigh, LenLow, LenHigh: DWORD): BOOL;
  external 'LockFile@kernel32.dll stdcall';
function TPSUnlockFile(hFile: LongInt; OffLow, OffHigh, LenLow, LenHigh: DWORD): BOOL;
  external 'UnlockFile@kernel32.dll stdcall';

// ---------------------------------------------------------------------------
// Zapis atomowy i prosty odczyt JSON
// ---------------------------------------------------------------------------

{ Atomowy zapis pliku: nowy plik tymczasowy obok + MoveFileEx(REPLACE_EXISTING |
  WRITE_THROUGH), kilka prób (np. antywirus trzyma plik). }
function AtomicWrite(const Path, Content: String): Boolean;
var
  Tmp: String;
  I: Integer;
begin
  Result := False;
  // Nazwa nieprzewidywalna i nieistniejąca: nie da się jej wcześniej podłożyć jako
  // dowiązania (zapis jako administrator w katalogu zapisywalnym dla Users).
  repeat
    Tmp := Path + '.tmp-installer-' + GetDateTimeString('hhnnsszzz', #0, #0) + '-' +
      IntToStr(Random(1000000));
  until TPSGetFileAttributes(Tmp) = -1;
  if not SaveStringToFile(Tmp, Content, False) then
  begin
    Log('Nie można zapisać ' + Tmp);
    Exit;
  end;
  LastMoveError := 0;
  for I := 1 to 10 do
  begin
    if MoveFileEx(Tmp, Path, MOVEFILE_REPLACE_EXISTING or MOVEFILE_WRITE_THROUGH) then
    begin
      Result := True;
      Exit;
    end;
    LastMoveError := DLLGetLastError;
    Sleep(200);
  end;
  DeleteFile(Tmp);
end;

{ Wartość pola tekstowego "Name": "..." z prostego JSON-a (bez pełnego
  parsera); '' gdy brak. Dopuszczone tylko znaki wersji SemVer. }
function JsonStringField(const Json, Name: String): String;
var
  P, I: Integer;
  S: String;
  C: Char;
begin
  Result := '';
  P := Pos('"' + Name + '"', Json);
  if P = 0 then Exit;
  S := Copy(Json, P + Length(Name) + 2, Length(Json));
  P := Pos(':', S);
  if P = 0 then Exit;
  S := Trim(Copy(S, P + 1, Length(S)));
  if (Length(S) = 0) or (S[1] <> '"') then Exit;
  for I := 2 to Length(S) do
  begin
    C := S[I];
    if C = '"' then
    begin
      Result := Copy(S, 2, I - 2);
      Exit;
    end;
    if not (((C >= '0') and (C <= '9')) or ((C >= 'a') and (C <= 'z')) or
            ((C >= 'A') and (C <= 'Z')) or (C = '.') or (C = '-')) then
      Exit;
  end;
end;

{ Liczba z pola "format" (1, gdy brak). }
function JsonFormat(const Json: String): Integer;
var
  P, I: Integer;
  S, D: String;
begin
  Result := 1;
  P := Pos('"format"', Json);
  if P = 0 then Exit;
  S := Copy(Json, P + 8, Length(Json));
  P := Pos(':', S);
  if P = 0 then Exit;
  S := Trim(Copy(S, P + 1, Length(S)));
  D := '';
  for I := 1 to Length(S) do
    if (S[I] >= '0') and (S[I] <= '9') then D := D + S[I] else Break;
  Result := StrToIntDef(D, 1);
end;

{ Niższa z dwóch wersji SemVer; B pusta albo niepoprawna – A. }
function TPSMinVersion(const A, B: String): String;
var
  Cmp: Integer;
begin
  Result := A;
  if B = '' then Exit;
  if GHCompareVersions(B, A, Cmp) and (Cmp < 0) then
    Result := B;
end;

// ---------------------------------------------------------------------------
// Katalogi stanu (W2)
// ---------------------------------------------------------------------------

function TPSIsRealDir(const Path: String): Boolean;
var
  A: LongInt;
begin
  A := TPSGetFileAttributes(Path);
  Result := (A <> -1) and ((A and TPS_ATTR_DIRECTORY) <> 0) and ((A and TPS_ATTR_REPARSE) = 0);
end;

{ Zwykły katalog pod Path: dowiązanie albo plik o tej nazwie są usuwane (samo
  dowiązanie – RemoveDirectory/DeleteFile nie wchodzą w cel), brak – tworzony. }
function TPSEnsureRealDir(const Path: String): Boolean;
var
  A: LongInt;
begin
  A := TPSGetFileAttributes(Path);
  if (A <> -1) and ((A and TPS_ATTR_REPARSE) <> 0) then
  begin
    Log('TeacherPlay: dowiązanie zamiast katalogu stanu – usuwane samo dowiązanie: ' + Path);
    if (A and TPS_ATTR_DIRECTORY) <> 0 then
      RemoveDir(Path)
    else
      DeleteFile(Path);
  end
  else if (A <> -1) and ((A and TPS_ATTR_DIRECTORY) = 0) then
  begin
    Log('TeacherPlay: plik zamiast katalogu stanu – usuwany: ' + Path);
    DeleteFile(Path);
  end;
  if TPSGetFileAttributes(Path) = -1 then
    CreateDir(Path);
  Result := TPSIsRealDir(Path);
end;

{ Otwiera katalog bez FILE_SHARE_DELETE (do TPSUnpinAll) i sprawdza go ponownie
  już przy otwartym uchwycie. }
function TPSPin(const Path: String): Boolean;
var
  H: LongInt;
  N: Integer;
begin
  Result := False;
  H := TPSCreateFile(Path, TPS_FILE_LIST_DIRECTORY or TPS_FILE_READ_ATTRIBUTES,
    TPS_SHARE_READ_WRITE, 0, TPS_OPEN_EXISTING,
    TPS_FLAG_BACKUP_SEMANTICS or TPS_FLAG_OPEN_REPARSE_POINT, 0);
  if H = -1 then
  begin
    Log('TeacherPlay: nie można otworzyć katalogu stanu (' + IntToStr(DLLGetLastError) + '): ' + Path);
    Exit;
  end;
  if not TPSIsRealDir(Path) then
  begin
    TPSCloseHandle(H);
    Log('TeacherPlay: katalog stanu podmieniony w trakcie: ' + Path);
    Exit;
  end;
  N := GetArrayLength(TPSPins);
  SetArrayLength(TPSPins, N + 1);
  TPSPins[N] := H;
  Result := True;
end;

procedure TPSUnpinAll();
var
  I: Integer;
begin
  for I := 0 to GetArrayLength(TPSPins) - 1 do
    TPSCloseHandle(TPSPins[I]);
  SetArrayLength(TPSPins, 0);
end;

function TPSIcacls(const Dir, Args: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{sys}\icacls.exe'), AddQuotes(Dir) + ' ' + Args + ' /Q', '',
    SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
  if not Result then
    Log('TeacherPlay: icacls ' + Args + ' (kod ' + IntToStr(Code) + '): ' + Dir);
end;

{ Uprawnienia katalogu (p. 3 w nagłówku). ChildRights – wpis dziedziczony przez
  zawartość, np. '(OI)(NP)(IO)(M)'. SetOwner = False tylko w uprzęży testowej
  (bez administratora nie da się ustawić właściciela). }
function TPSApplyAcl(const Dir, ChildRights: String; SetOwner: Boolean): Boolean;
begin
  Result := False;
  if SetOwner and not TPSIcacls(Dir, '/setowner ' + TPS_SID_ADMINS) then Exit;
  if not TPSIcacls(Dir, '/reset') then Exit;
  if not TPSIcacls(Dir, '/grant ' + TPS_SID_USERS + ':' + TPS_DIR_SELF_RIGHTS) then Exit;
  if not TPSIcacls(Dir, '/grant ' + TPS_SID_USERS + ':' + ChildRights) then Exit;
  Result := True;
end;

{ Kroki 1–3 dla katalogu stanu Root i wersji Version. Why – ścieżka do komunikatu. }
function TPSSecureStateDir(const Root, Version: String; SetOwner: Boolean; var Why: String): Boolean;
var
  Dirs: TArrayOfString;
  Exe: String;
  I: Integer;
  A: LongInt;
begin
  Result := False;
  SetArrayLength(Dirs, 3);
  Dirs[0] := Root;
  Dirs[1] := Root + '\versions';
  Dirs[2] := Root + '\versions\' + Version;
  for I := 0 to 2 do
  begin
    Why := Dirs[I];
    if not TPSEnsureRealDir(Dirs[I]) then
    begin
      Log('TeacherPlay: nie można utworzyć zwykłego katalogu: ' + Dirs[I]);
      Exit;
    end;
    if not TPSPin(Dirs[I]) then Exit;
  end;
  // Plik programu z [Files] nie może być dowiązaniem (zapis przez dowiązanie).
  Exe := Dirs[2] + '\{#AppExe}';
  A := TPSGetFileAttributes(Exe);
  if (A <> -1) and ((A and TPS_ATTR_REPARSE) <> 0) then
  begin
    Log('TeacherPlay: dowiązanie zamiast programu – usuwane: ' + Exe);
    if (A and TPS_ATTR_DIRECTORY) <> 0 then RemoveDir(Exe) else DeleteFile(Exe);
  end;
  Why := Root;
  if not TPSApplyAcl(Root, '(OI)(NP)(IO)(M)', SetOwner) then Exit;
  Why := Dirs[1];
  if not TPSApplyAcl(Dirs[1], '(OI)(CI)(IO)(M)', SetOwner) then Exit;
  Why := '';
  Result := True;
end;

// ---------------------------------------------------------------------------
// Blokada current.lock (D4)
// ---------------------------------------------------------------------------

{ Blokada wyłączna current.lock (cały zakres, jak File::try_lock launchera), z
  ponowieniami do TimeoutMs. Dowiązanie pod tą nazwą jest otwierane jako ono samo
  (FILE_FLAG_OPEN_REPARSE_POINT), bez tworzenia pliku w miejscu docelowym. }
function TPSLockState(const Dir: String; TimeoutMs: Integer): Boolean;
var
  H: LongInt;
  Waited: Integer;
begin
  Result := False;
  TPSLockHandle := 0;
  H := TPSCreateFile(Dir + '\current.lock', TPS_GENERIC_READ or TPS_GENERIC_WRITE,
    TPS_SHARE_ALL, 0, TPS_OPEN_ALWAYS, TPS_FLAG_OPEN_REPARSE_POINT, 0);
  if H = -1 then
  begin
    Log('TeacherPlay: nie można otworzyć current.lock (' + IntToStr(DLLGetLastError) + ')');
    Exit;
  end;
  Waited := 0;
  while not TPSLockFile(H, 0, 0, $FFFFFFFF, $FFFFFFFF) do
  begin
    if Waited >= TimeoutMs then
    begin
      TPSCloseHandle(H);
      Log('TeacherPlay: current.lock zajęty przez ' + IntToStr(TimeoutMs) + ' ms');
      Exit;
    end;
    Sleep(100);
    Waited := Waited + 100;
  end;
  TPSLockHandle := H;
  Result := True;
end;

procedure TPSUnlockState();
begin
  if TPSLockHandle <> 0 then
  begin
    TPSUnlockFile(TPSLockHandle, 0, 0, $FFFFFFFF, $FFFFFFFF);
    TPSCloseHandle(TPSLockHandle);
    TPSLockHandle := 0;
  end;
end;

// ---------------------------------------------------------------------------
// current.json i launcher.json
// ---------------------------------------------------------------------------

// Ustawienie wersji aktywnej w current.json po skopiowaniu plików.
//   - brak pliku: {"active":"X"} (minimalny plik, PROGRESS.md Faza 5);
//   - active = X: plik bez zmian (reinstalacja tej samej wersji);
//   - inna wersja: {"active":"X","previous":"<stara>"} – świadoma instalacja
//     przez użytkownika, więc pinned/failed_versions/boot są zerowane;
//   - format > 1 (nowszy program): plik bez zmian, tylko wpis w logu.
// Niepowodzenie nie przerywa instalacji: launcher odbuduje stan ze skanu
// versions\ (najnowsza = active). current.json jest zapisywalny dla Users, więc
// nie wpływa na próg wersji (P2-W3 – próg liczy TPSComputeFloor).
procedure TPSWriteCurrentJsonLocked(const Dir, Active: String);
var
  Path, Old, Previous, Json: String;
  Raw: AnsiString;
begin
  Path := Dir + '\current.json';
  Previous := '';
  if FileExists(Path) then
  begin
    if LoadStringFromFile(Path, Raw) then
    begin
      Old := String(Raw);
      if JsonFormat(Old) > 1 then
      begin
        Log('current.json ma nowszy format – bez zmian');
        Exit;
      end;
      Previous := JsonStringField(Old, 'active');
      if Previous = Active then
      begin
        Log('current.json: wersja ' + Active + ' już aktywna – bez zmian');
        Exit;
      end;
      if (Previous <> '') and
         not FileExists(Dir + '\versions\' + Previous + '\{#AppExe}') then
        Previous := '';
    end;
  end;
  Json := '{"format":1,"active":"' + Active + '"';
  if Previous <> '' then
    Json := Json + ',"previous":"' + Previous + '"';
  Json := Json + '}' + #13#10;
  if AtomicWrite(Path, Json) then
    Log('current.json: ' + Json)
  else
    Log(FmtMessage(CustomMessage('StateWriteFailed'), [Path, IntToStr(LastMoveError)]));
end;

procedure WriteCurrentJsonIn(const Dir, Active: String);
begin
  if not TPSLockState(Dir, TPS_LOCK_TIMEOUT_MS) then
    Log('TeacherPlay: current.json zapisywany bez blokady current.lock');
  try
    TPSWriteCurrentJsonLocked(Dir, Active);
  finally
    TPSUnlockState();
  end;
end;

// ---------------------------------------------------------------------------
// Próg wersji w launcher.json (W1, P2-W3)
// ---------------------------------------------------------------------------
//
// Próg (min_version) liczony wyłącznie z danych, których zwykły użytkownik nie
// zmieni: wersja wbudowana w ten instalator, min_version z dotychczasowego
// launcher.json w katalogu launchera (Program Files: {app} oraz katalog
// z HKLM\Software\TeacherPlay\InstallDir) i wersja poprzedniej instalacji
// z klucza deinstalacji w HKLM (DisplayVersion, zapisuje go Inno). Nigdy
// z current.json ani z zawartości versions\ (zapisywalne dla Users).
//
//   Floor = max(próg dotychczasowy, min(instalowana, poprzednio instalowana))
//   – reinstalacja tej samej wersji: próg dotychczasowy (albo instalowana);
//   – brak poprzedniej instalacji: instalowana.
// Próg nigdy nie spada: instalacja wersji niższej niż próg dotychczasowy jest
// przerywana w PrepareToInstall (FloorDowngrade) – najpierw deinstalacja.
// Poprzednio instalowana wersja w progu zostawia możliwość powrotu („Wróć…”)
// do wersji sprzed tej instalacji.

var
  // Ustalone w PrepareToInstall (przed nadpisaniem plików i klucza deinstalacji).
  TPSOldFloor, TPSPrevInstalled: String;

{ Poprawna wersja SemVer (porównanie z github-check.iss) albo ''. }
function TPSValidVersion(const V: String): String;
var
  Cmp: Integer;
begin
  Result := '';
  if (V <> '') and GHCompareVersions(V, V, Cmp) then
    Result := V;
end;

{ Wyższa z dwóch wersji; pusta albo niepoprawna jest pomijana. }
function TPSMaxVersion(const A, B: String): String;
var
  Cmp: Integer;
begin
  Result := TPSValidVersion(A);
  if TPSValidVersion(B) = '' then Exit;
  if (Result = '') or (GHCompareVersions(B, Result, Cmp) and (Cmp > 0)) then
    Result := B;
end;

{ min_version z launcher.json w katalogu AppDir ('' – brak pliku albo pola). }
function TPSReadLauncherFloor(const AppDir: String): String;
var
  Raw: AnsiString;
begin
  Result := '';
  if (AppDir = '') or not FileExists(AddBackslash(AppDir) + 'launcher.json') then Exit;
  if LoadStringFromFile(AddBackslash(AppDir) + 'launcher.json', Raw) then
    Result := TPSValidVersion(JsonStringField(String(Raw), 'min_version'));
end;

{ Próg dla launcher.json (opis wyżej). OldFloor i PrevInstalled – z zaufanych
  źródeł, '' gdy brak. }
function TPSComputeFloor(const Active, OldFloor, PrevInstalled: String): String;
var
  Old, Prev: String;
begin
  Old := TPSValidVersion(OldFloor);
  Prev := TPSValidVersion(PrevInstalled);
  if (Prev = '') or (Prev = Active) then
  begin
    // Reinstalacja albo brak danych o poprzedniej instalacji.
    if (Prev = Active) and (Old <> '') then
      Result := Old
    else
      Result := Active;
  end else
    Result := TPSMinVersion(Active, Prev);
  Result := TPSMaxVersion(Old, Result);
end;

{ Czy instalacja Active obniżyłaby próg OldFloor (wtedy przerwanie). }
function TPSBelowFloor(const Active, OldFloor: String): Boolean;
var
  Cmp: Integer;
begin
  Result := (TPSValidVersion(OldFloor) <> '') and
    GHCompareVersions(Active, OldFloor, Cmp) and (Cmp < 0);
end;

{ Zaufane dane o dotychczasowej instalacji „dla wszystkich” (rejestr HKLM
  i launcher.json w katalogach launchera). }
procedure TPSLoadTrustedFloor(const AppDir: String);
var
  RegDir, V: String;
begin
  TPSOldFloor := TPSReadLauncherFloor(AppDir);
  if RegQueryStringValue(HKLM, 'Software\{#AppName}', 'InstallDir', RegDir) then
    TPSOldFloor := TPSMaxVersion(TPSOldFloor, TPSReadLauncherFloor(RegDir));
  TPSPrevInstalled := '';
  if RegQueryStringValue(HKLM,
       'Software\Microsoft\Windows\CurrentVersion\Uninstall\{{#AppGuid}}_is1',
       'DisplayVersion', V) then
    TPSPrevInstalled := TPSValidVersion(V);
  Log('TeacherPlay: próg dotychczasowy "' + TPSOldFloor + '", poprzednia instalacja "' +
    TPSPrevInstalled + '"');
end;

{ „Dla wszystkich”: launcher.json w katalogu launchera z progiem wersji (W1). }
procedure WriteLauncherJson(const AppDir, Floor: String);
var
  Path, Json: String;
begin
  Path := AppDir + '\launcher.json';
  Json := '{"scope":"all-users","min_version":"' + Floor + '"}' + #13#10;
  if AtomicWrite(Path, Json) then
    Log('launcher.json: ' + Json)
  else
    Log(FmtMessage(CustomMessage('StateWriteFailed'), [Path, IntToStr(LastMoveError)]));
end;

{ PrepareToInstall („dla wszystkich”): zaufany próg dotychczasowy; komunikat
  błędu, gdy instalowana wersja jest niższa (przerwanie), inaczej ''. }
function TPSCheckFloor(const AppDir, Active: String): String;
begin
  Result := '';
  TPSLoadTrustedFloor(AppDir);
  if TPSBelowFloor(Active, TPSOldFloor) then
  begin
    Log('TeacherPlay: wersja ' + Active + ' niższa niż próg ' + TPSOldFloor + ' – przerwanie');
    Result := FmtMessage(CustomMessage('FloorDowngrade'), [TPSOldFloor, Active]);
  end;
end;

{ ssPostInstall: current.json, a „dla wszystkich” także launcher.json z progiem
  z danych zebranych w TPSCheckFloor. }
procedure TPSFinishInstall(const Dir, AppDir, Active: String; AdminMode: Boolean);
begin
  WriteCurrentJsonIn(Dir, Active);
  if AdminMode then
    WriteLauncherJson(AppDir, TPSComputeFloor(Active, TPSOldFloor, TPSPrevInstalled));
end;

// ---------------------------------------------------------------------------
// Zdarzenia
// ---------------------------------------------------------------------------

<event('PrepareToInstall')>
function TPSPrepareToInstall(var NeedsRestart: Boolean): String;
var
  Why: String;
begin
  Result := '';
  if not IsAdminInstallMode then Exit;
  Result := TPSCheckFloor(ExpandConstant('{app}'), '{#AppVersion}');
  if Result <> '' then Exit;
  if not TPSSecureStateDir(StateDir(''), '{#AppVersion}', True, Why) then
  begin
    TPSUnpinAll();
    Result := FmtMessage(CustomMessage('StateDirUnsafe'), [Why]);
  end;
end;

<event('CurStepChanged')>
procedure TPSCurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    TPSFinishInstall(StateDir(''), ExpandConstant('{app}'), '{#AppVersion}', IsAdminInstallMode);
    TPSUnpinAll();
  end;
end;

<event('DeinitializeSetup')>
procedure TPSDeinitializeSetup();
begin
  TPSUnlockState();
  TPSUnpinAll();
end;
