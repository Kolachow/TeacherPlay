// ============================================================================
// Sprawdzenie nowszej wersji na GitHubie przed instalacją (PLAN.md §4.4).
// Licencja: GPL-3.0-or-later.
//
// Przebieg (zdarzenie InitializeSetup, przed kreatorem):
//   1. Zapytanie GET {#GHApiUrl} przez WinHTTP COM (WinHttp.WinHttpRequest.5.1)
//      w trybie asynchronicznym: SetTimeouts(1000,1000,1000,1500) i twardy limit
//      całkowity GH_LIMIT_MS = 3000 ms liczony od utworzenia obiektu COM.
//      W czasie oczekiwania pętla MsgWaitForMultipleObjects (50 ms) + obsługa
//      komunikatów okien (PeekMessage/DispatchMessage), więc proces nie
//      „zamarza”. Po 3 s: Abort() i instalacja wbudowanej wersji.
//      Brak sieci, proxy, błąd TLS, kod HTTP ≠ 200 (np. limit API 403/429),
//      zły JSON = ciche przejście do instalacji wbudowanej wersji (tylko log).
//   2. Wydanie musi mieć znacznik vX.Y.Z (SemVer bez -pre i +build), nie może
//      być szkicem ani „pre-release”, musi zawierać zasoby
//      TeacherPlay-X.Y.Z-setup.exe i SHA256SUMS. Przełączenie tylko, gdy X.Y.Z
//      jest semantycznie wyższa niż wbudowana {#AppVersion}.
//   3. Okno z paskiem postępu (bez okna przy /VERYSILENT; przycisk „Pomiń” –
//      bez niego przy /NOCANCEL) i DownloadTemporaryFile do {tmp}:
//      najpierw SHA256SUMS (≤ 64 KiB), potem instalator (rozmiar z API,
//      ≤ 256 MiB, skrót z SHA256SUMS sprawdzany przez Inno). Adresy budowane
//      z {#GHDownloadBase}<znacznik>/<nazwa> (nie z browser_download_url).
//   4. Weryfikacja przy otwartym uchwycie, który blokuje zapis i usunięcie
//      pliku (CreateFile z FILE_SHARE_READ) aż do końca procesu:
//      rozmiar = rozmiar z API, SHA-256 = wpis w SHA256SUMS, wersja pliku
//      (VERSIONINFO) = X.Y.Z.0 (podpisany stary instalator pod nowym
//      znacznikiem nie przejdzie), podpis Authenticode (niżej).
//   5. Uruchomienie nowego instalatora z parametrami (niżej), czekanie na jego
//      zakończenie, sprzątnięcie {tmp} i zakończenie bieżącego procesu z kodem
//      wyjścia nowego instalatora (ExitProcess) – skrypty wdrożeniowe
//      dostają prawdziwy wynik instalacji.
//   Każdy błąd w krokach 3–5 przed startem nowego instalatora = instalacja
//   wbudowanej wersji, wpis w logu, pobrany plik nie jest uruchamiany.
//
// Podpis (reguła analogiczna do launchera i tp-update, PROGRESS.md Faza 5):
//   - bieżący instalator ({srcexe}) podpisany ważnie → nowy musi mieć ważny,
//     zaufany podpis z identycznym Subject DN certyfikatu i tą samą organizacją
//     urzędu wystawcy (O= z Issuer DN; D2 – ten sam DN od innego urzędu
//     nie przejdzie);
//   - bieżący instalator niepodpisany (build deweloperski) → nowy musi mieć
//     ważny, zaufany podpis dowolnego wydawcy (jak tp-update przy
//     niepodpisanym launcherze; niepodpisany nowy instalator nigdy nie
//     zostanie uruchomiony);
//   - bieżący instalator z podpisem nieważnym/niezaufanym → brak przełączenia.
//   Sprawdzenie: Get-AuthenticodeSignature (WinVerifyTrust) w PowerShell 5.1
//   z {sys}; brak PowerShella lub błąd = brak przełączenia.
//
// Parametry nowego instalatora: /TPNOCHECK (ochrona przed pętlą – nowy
// instalator nie sprawdza GitHuba), /LANG=<wybrany język>, /ALLUSERS albo
// /CURRENTUSER (wybrany tryb; proces podniesiony przekazuje uprawnienia
// dziecku), oraz przepisane z wiersza poleceń: /SILENT, /VERYSILENT,
// /SUPPRESSMSGBOXES, /NOCANCEL, /NORESTART, /SP-, /NOSTYLE, /NOICONS,
// /LOG, /LOG="…" (nowy instalator pisze do <plik>-<wersja>.log, bo bieżący
// trzyma plik otwarty), /DIR=, /GROUP=, /TASKS=, /MERGETASKS=, /COMPONENTS=,
// /TYPE=, /LOADINF=, /SAVEINF=, /RESTARTEXITCODE= i flagi
// *CLOSEAPPLICATIONS / *RESTARTAPPLICATIONS / *REDIRECTIONGUARD.
//
// /TPNOCHECK można też podać ręcznie (np. wdrożenie konkretnej wersji albo
// test builda deweloperskiego bez przełączania na wydanie z GitHuba).
//
// Uwaga dla innych plików: po przełączeniu proces kończy się przez
// ExitProcess, więc DeinitializeSetup i sprzątanie Inno nie są wywoływane
// ({tmp} usuwa GHFinish). Kod potrzebny także wtedy nie może polegać na
// DeinitializeSetup.
// ============================================================================

#ifndef GHApiUrl
  #define GHApiUrl "https://api.github.com/repos/Kolachow/TeacherPlay/releases/latest"
#endif
#ifndef GHDownloadBase
  #define GHDownloadBase "https://github.com/Kolachow/TeacherPlay/releases/download/"
#endif

[Code]
const
  GH_LIMIT_MS = 3000;
  GH_POLL_MS = 50;
  GH_ABORT_RESERVE_MS = 100;      // zapas na Abort() i zwolnienie COM
  GH_MAX_JSON = 1048576;          // 1 MiB odpowiedzi API
  GH_MAX_SUMS = 65536;            // SHA256SUMS ≤ 64 KiB (jak tp-update)
  GH_MAX_SETUP = 268435456;       // instalator ≤ 256 MiB
  GH_MAX_ASSETS = 200;
  GH_SUMS_NAME = 'SHA256SUMS';
  GH_QS_ALLINPUT = $04FF;
  GH_PM_REMOVE = $0001;
  GH_GENERIC_READ = $80000000;
  GH_FILE_SHARE_READ = $1;
  GH_OPEN_EXISTING = 3;
  GH_INVALID_HANDLE = -1;

type
  TGHMsg = record
    Wnd, Message, WParam, LParam, Time, PtX, PtY, Priv: Cardinal;
  end;

  TGHRelease = record
    Tag: String;
    Draft, Prerelease: Boolean;
    TagCount: Integer;
    AssetNames: TArrayOfString;
    AssetSizes: array of Int64;
  end;

var
  GHForm: TSetupForm;
  GHStatusLbl, GHSizeLbl: TNewStaticText;
  GHBar: TNewProgressBar;
  GHSkipped: Boolean;
  GHByteLimit: Int64;             // limit bajtów bieżącego pobierania
  GHExpected: Int64;              // oczekiwany rozmiar (pasek postępu)
  GHLockHandle: Integer;

function GHGetTickCount(): Cardinal;
  external 'GetTickCount@kernel32.dll stdcall';
function GHMsgWait(nCount: Cardinal; pHandles: Integer; fWaitAll: BOOL;
  dwMilliseconds, dwWakeMask: Cardinal): Cardinal;
  external 'MsgWaitForMultipleObjects@user32.dll stdcall';
function GHPeekMessage(var Msg: TGHMsg; hWnd: Integer; MsgMin, MsgMax, RemoveMsg: Cardinal): BOOL;
  external 'PeekMessageW@user32.dll stdcall';
function GHTranslateMessage(var Msg: TGHMsg): BOOL;
  external 'TranslateMessage@user32.dll stdcall';
function GHDispatchMessage(var Msg: TGHMsg): Integer;
  external 'DispatchMessageW@user32.dll stdcall';
function GHCreateFile(lpFileName: String; dwDesiredAccess, dwShareMode, lpSecurityAttributes,
  dwCreationDisposition, dwFlagsAndAttributes, hTemplateFile: DWORD): Integer;
  external 'CreateFileW@kernel32.dll stdcall';
function GHCloseHandle(hObject: Integer): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';
procedure GHExitProcess(uExitCode: Cardinal);
  external 'ExitProcess@kernel32.dll stdcall';

procedure GHLog(const S: String);
begin
  Log('TeacherPlay GitHub: ' + S);
end;

// Komunikat w jednej linii (komunikaty COM kończą się CR LF).
function GHOneLine(const S: String): String;
begin
  Result := S;
  StringChangeEx(Result, #13, ' ', True);
  StringChangeEx(Result, #10, ' ', True);
  Result := Trim(Result);
end;

// ---------------------------------------------------------------------------
// Czas i komunikaty okien
// ---------------------------------------------------------------------------

// Milisekundy od Start (odporne na przekręcenie licznika po 49 dniach).
function GHElapsed(Start: Cardinal): Int64;
begin
  Result := Int64(GHGetTickCount()) - Int64(Start);
  if Result < 0 then
    Result := Result + 4294967296;
end;

// Obsługa zaległych komunikatów okien (odmalowanie, przycisk „Pomiń”).
procedure GHPump();
var
  Msg: TGHMsg;
  N: Integer;
begin
  for N := 1 to 500 do
  begin
    if not GHPeekMessage(Msg, 0, 0, 0, GH_PM_REMOVE) then
      Break;
    GHTranslateMessage(Msg);
    GHDispatchMessage(Msg);
  end;
end;

// Czekanie do Ms milisekund z obsługą komunikatów (budzi się przy komunikacie).
procedure GHWait(Ms: Cardinal);
begin
  GHMsgWait(0, 0, False, Ms, GH_QS_ALLINPUT);
  GHPump();
end;

// ---------------------------------------------------------------------------
// Pomocnicze: znaki, parametry
// ---------------------------------------------------------------------------

function GHCh(const S: String; P: Integer): Char;
begin
  if (P >= 1) and (P <= Length(S)) then
    Result := S[P]
  else
    Result := #0;
end;

function GHIsDigit(C: Char): Boolean;
begin
  Result := (C >= '0') and (C <= '9');
end;

function GHIsHex(const S: String): Boolean;
var
  I: Integer;
  C: Char;
begin
  Result := Length(S) > 0;
  for I := 1 to Length(S) do
  begin
    C := S[I];
    if not (GHIsDigit(C) or ((C >= 'a') and (C <= 'f')) or ((C >= 'A') and (C <= 'F'))) then
    begin
      Result := False;
      Exit;
    end;
  end;
end;

function GHIsAlnum(C: Char): Boolean;
begin
  Result := GHIsDigit(C) or ((C >= 'a') and (C <= 'z')) or ((C >= 'A') and (C <= 'Z'));
end;

// Czy w wierszu poleceń jest flaga Name (np. '/TPNOCHECK'), bez wartości.
function GHHasParam(const Name: String): Boolean;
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

// ---------------------------------------------------------------------------
// SemVer: X.Y.Z[-pre], bez zer wiodących; '+build' odrzucany.
// ---------------------------------------------------------------------------

// Liczba bez zer wiodących, najwyżej 9 cyfr.
function GHParseNum(const S: String; var N: Integer): Boolean;
var
  I: Integer;
begin
  Result := False;
  N := 0;
  if (Length(S) = 0) or (Length(S) > 9) then Exit;
  if (Length(S) > 1) and (S[1] = '0') then Exit;
  for I := 1 to Length(S) do
    if not GHIsDigit(S[I]) then Exit;
  N := StrToInt(S);
  Result := True;
end;

// Identyfikatory pre-release: niepuste, [0-9A-Za-z-], liczbowe bez zer wiodących.
function GHValidPre(const Pre: String): Boolean;
var
  I, J, Start: Integer;
  Id: String;
  AllDigits: Boolean;
begin
  Result := False;
  if Pre = '' then Exit;
  Start := 1;
  for I := 1 to Length(Pre) + 1 do
  begin
    if (I > Length(Pre)) or (Pre[I] = '.') then
    begin
      Id := Copy(Pre, Start, I - Start);
      if Id = '' then Exit;
      // Identyfikator liczbowy bez zer wiodących.
      AllDigits := True;
      for J := 1 to Length(Id) do
        if not GHIsDigit(Id[J]) then AllDigits := False;
      if AllDigits and (Length(Id) > 1) and (Id[1] = '0') then Exit;
      Start := I + 1;
    end
    else if not (GHIsAlnum(Pre[I]) or (Pre[I] = '-')) then
      Exit;
  end;
  Result := True;
end;

function GHParseSemVer(const V: String; var Major, Minor, Patch: Integer; var Pre: String): Boolean;
var
  Core, Rest: String;
  P: Integer;
begin
  Result := False;
  Major := 0; Minor := 0; Patch := 0; Pre := '';
  if (V = '') or (Pos('+', V) > 0) then Exit;
  P := Pos('-', V);
  if P > 0 then
  begin
    Core := Copy(V, 1, P - 1);
    Pre := Copy(V, P + 1, Length(V));
    if not GHValidPre(Pre) then Exit;
  end
  else
    Core := V;
  P := Pos('.', Core);
  if P = 0 then Exit;
  if not GHParseNum(Copy(Core, 1, P - 1), Major) then Exit;
  Rest := Copy(Core, P + 1, Length(Core));
  P := Pos('.', Rest);
  if P = 0 then Exit;
  if not GHParseNum(Copy(Rest, 1, P - 1), Minor) then Exit;
  if not GHParseNum(Copy(Rest, P + 1, Length(Rest)), Patch) then Exit;
  Result := True;
end;

// Kolejny identyfikator pre-release od pozycji P (P przesuwane za kropkę).
function GHNextId(const S: String; var P: Integer): String;
var
  Q: Integer;
begin
  Q := P;
  while (Q <= Length(S)) and (S[Q] <> '.') do
    Q := Q + 1;
  Result := Copy(S, P, Q - P);
  P := Q + 1;
end;

function GHIsNumericId(const S: String): Boolean;
var
  I: Integer;
begin
  Result := S <> '';
  for I := 1 to Length(S) do
    if not GHIsDigit(S[I]) then Result := False;
end;

// Porównanie pre-release według SemVer 2.0 (A, B niepuste i poprawne).
function GHComparePre(const A, B: String): Integer;
var
  PA, PB, NA, NB: Integer;
  IA, IB: String;
begin
  PA := 1; PB := 1;
  Result := 0;
  while True do
  begin
    if (PA > Length(A) + 1) and (PB > Length(B) + 1) then Exit;
    if PA > Length(A) + 1 then begin Result := -1; Exit; end;
    if PB > Length(B) + 1 then begin Result := 1; Exit; end;
    IA := GHNextId(A, PA);
    IB := GHNextId(B, PB);
    if GHIsNumericId(IA) and GHIsNumericId(IB) then
    begin
      // Dłuższa liczba (bez zer wiodących) jest większa.
      if Length(IA) <> Length(IB) then
      begin
        if Length(IA) < Length(IB) then Result := -1 else Result := 1;
        Exit;
      end;
      NA := CompareStr(IA, IB);
      if NA <> 0 then begin if NA < 0 then Result := -1 else Result := 1; Exit; end;
    end
    else if GHIsNumericId(IA) then begin Result := -1; Exit; end
    else if GHIsNumericId(IB) then begin Result := 1; Exit; end
    else
    begin
      NB := CompareStr(IA, IB);
      if NB <> 0 then begin if NB < 0 then Result := -1 else Result := 1; Exit; end;
    end;
  end;
end;

// Porównanie wersji SemVer: Cmp = -1/0/1. False, gdy któraś niepoprawna.
function GHCompareVersions(const A, B: String; var Cmp: Integer): Boolean;
var
  A1, A2, A3, B1, B2, B3: Integer;
  PreA, PreB: String;
begin
  Cmp := 0;
  Result := GHParseSemVer(A, A1, A2, A3, PreA) and GHParseSemVer(B, B1, B2, B3, PreB);
  if not Result then Exit;
  if A1 <> B1 then begin if A1 < B1 then Cmp := -1 else Cmp := 1; Exit; end;
  if A2 <> B2 then begin if A2 < B2 then Cmp := -1 else Cmp := 1; Exit; end;
  if A3 <> B3 then begin if A3 < B3 then Cmp := -1 else Cmp := 1; Exit; end;
  if (PreA = '') and (PreB = '') then Exit;
  if PreA = '' then begin Cmp := 1; Exit; end;
  if PreB = '' then begin Cmp := -1; Exit; end;
  Cmp := GHComparePre(PreA, PreB);
end;

// Wersja ze znacznika wydania: tylko 'vX.Y.Z' (stabilna, bez -pre i +build).
function GHVersionFromTag(const Tag: String; var Version: String): Boolean;
var
  A, B, C: Integer;
  Pre: String;
begin
  Result := False;
  Version := '';
  if (Length(Tag) < 6) or (Tag[1] <> 'v') then Exit;
  Version := Copy(Tag, 2, Length(Tag));
  if not GHParseSemVer(Version, A, B, C, Pre) or (Pre <> '') then
  begin
    Version := '';
    Exit;
  end;
  Result := True;
end;

// ---------------------------------------------------------------------------
// Minimalny parser JSON odpowiedzi API (tylko klucze najwyższego poziomu
// tag_name, draft, prerelease i assets[].name/size; reszta pomijana
// z poprawną obsługą napisów i zagnieżdżeń, więc tekst w „body” nie myli).
// ---------------------------------------------------------------------------

procedure GHSkipWs(const S: String; var P: Integer);
var
  C: Char;
begin
  while P <= Length(S) do
  begin
    C := S[P];
    if (C = ' ') or (C = #9) or (C = #10) or (C = #13) then
      P := P + 1
    else
      Exit;
  end;
end;

// Napis JSON od '"' w P. Capture=False – tylko pominięcie (bez kopiowania).
// \uXXXX spoza ASCII → '?', więc taki tekst nigdy nie pasuje do oczekiwanych nazw.
function GHReadStr(const S: String; var P: Integer; Capture: Boolean; var Value: String): Boolean;
var
  C: Char;
  H: String;
  Code: Integer;
begin
  Result := False;
  Value := '';
  if GHCh(S, P) <> '"' then Exit;
  P := P + 1;
  while P <= Length(S) do
  begin
    C := S[P];
    if C = '"' then
    begin
      P := P + 1;
      Result := True;
      Exit;
    end;
    if Ord(C) < 32 then Exit;
    if C = '\' then
    begin
      P := P + 1;
      C := GHCh(S, P);
      if (C = '"') or (C = '\') or (C = '/') then
      begin
        if Capture then Value := Value + C;
      end
      else if (C = 'b') or (C = 'f') or (C = 'n') or (C = 'r') or (C = 't') then
      begin
        if Capture then Value := Value + '?';
      end
      else if C = 'u' then
      begin
        H := Copy(S, P + 1, 4);
        if (Length(H) <> 4) or not GHIsHex(H) then Exit;
        Code := StrToInt('$' + H);
        if Capture then
        begin
          if (Code >= 32) and (Code < 127) then
            Value := Value + Chr(Code)
          else
            Value := Value + '?';
        end;
        P := P + 4;
      end
      else
        Exit;
    end
    else if Capture then
      Value := Value + C;
    if Capture and (Length(Value) > 1024) then Exit;
    P := P + 1;
  end;
end;

function GHIsLitChar(C: Char): Boolean;
begin
  Result := GHIsAlnum(C) or (C = '.') or (C = '+') or (C = '-');
end;

// Literał (liczba, true, false, null).
function GHReadLit(const S: String; var P: Integer; var Lit: String): Boolean;
var
  Q: Integer;
begin
  Q := P;
  while GHIsLitChar(GHCh(S, Q)) do
    Q := Q + 1;
  Lit := Copy(S, P, Q - P);
  P := Q;
  Result := (Lit <> '') and (Length(Lit) <= 32);
end;

// Pominięcie dowolnej wartości (iteracyjnie, głębokość ≤ 64).
function GHSkipValue(const S: String; var P: Integer): Boolean;
var
  Depth: Integer;
  C: Char;
  Dummy: String;
begin
  Result := False;
  Depth := 0;
  repeat
    GHSkipWs(S, P);
    C := GHCh(S, P);
    if C = '"' then
    begin
      if not GHReadStr(S, P, False, Dummy) then Exit;
    end
    else if (C = '{') or (C = '[') then
    begin
      Depth := Depth + 1;
      if Depth > 64 then Exit;
      P := P + 1;
    end
    else if (C = '}') or (C = ']') then
    begin
      if Depth = 0 then Exit;
      Depth := Depth - 1;
      P := P + 1;
    end
    else if (C = ',') or (C = ':') then
    begin
      if Depth = 0 then Exit;
      P := P + 1;
    end
    else if GHIsLitChar(C) then
    begin
      if not GHReadLit(S, P, Dummy) then Exit;
    end
    else
      Exit;
  until Depth = 0;
  Result := True;
end;

// Klucz obiektu i dwukropek; P za dwukropkiem (na początku wartości).
function GHReadKey(const S: String; var P: Integer; var Key: String): Boolean;
begin
  Result := False;
  GHSkipWs(S, P);
  if not GHReadStr(S, P, True, Key) then Exit;
  GHSkipWs(S, P);
  if GHCh(S, P) <> ':' then Exit;
  P := P + 1;
  GHSkipWs(S, P);
  Result := True;
end;

// Po wartości: ',' (dalej, Last=False) albo zamknięcie Close (Last=True).
function GHAfterValue(const S: String; var P: Integer; Close: Char; var Last: Boolean): Boolean;
begin
  Result := True;
  GHSkipWs(S, P);
  if GHCh(S, P) = ',' then
  begin
    Last := False;
    P := P + 1;
  end
  else if GHCh(S, P) = Close then
  begin
    Last := True;
    P := P + 1;
  end
  else
    Result := False;
end;

function GHReadBool(const S: String; var P: Integer; var B: Boolean): Boolean;
var
  Lit: String;
begin
  Result := GHReadLit(S, P, Lit);
  if not Result then Exit;
  if Lit = 'true' then B := True
  else if Lit = 'false' then B := False
  else if Lit = 'null' then B := False
  else Result := False;
end;

// Jeden obiekt z tablicy assets: name i size (reszta pomijana).
function GHParseAsset(const S: String; var P: Integer; var R: TGHRelease): Boolean;
var
  Key, Name, Lit: String;
  Size: Int64;
  Last: Boolean;
  N, I: Integer;
begin
  Result := False;
  Name := '';
  Size := -1;
  P := P + 1;   // '{'
  GHSkipWs(S, P);
  if GHCh(S, P) = '}' then
    P := P + 1
  else
    repeat
      if not GHReadKey(S, P, Key) then Exit;
      if (Key = 'name') and (GHCh(S, P) = '"') then
      begin
        if not GHReadStr(S, P, True, Name) then Exit;
      end
      else if (Key = 'size') and GHIsDigit(GHCh(S, P)) then
      begin
        if not GHReadLit(S, P, Lit) then Exit;
        Size := -1;
        if Length(Lit) <= 15 then
        begin
          Size := 0;
          for I := 1 to Length(Lit) do
            if GHIsDigit(Lit[I]) then
              Size := Size * 10 + (Ord(Lit[I]) - Ord('0'))
            else
              Size := -1;
          if Size < 0 then Size := -1;
        end;
      end
      else if not GHSkipValue(S, P) then
        Exit;
      if not GHAfterValue(S, P, '}', Last) then Exit;
    until Last;
  N := GetArrayLength(R.AssetNames);
  if N >= GH_MAX_ASSETS then Exit;
  SetArrayLength(R.AssetNames, N + 1);
  SetArrayLength(R.AssetSizes, N + 1);
  R.AssetNames[N] := Name;
  R.AssetSizes[N] := Size;
  Result := True;
end;

function GHParseAssets(const S: String; var P: Integer; var R: TGHRelease): Boolean;
var
  Last: Boolean;
begin
  Result := False;
  if GHCh(S, P) <> '[' then
  begin
    // assets innego typu (np. null) – pomijamy; wydanie bez zasobów odpadnie niżej.
    Result := GHSkipValue(S, P);
    Exit;
  end;
  P := P + 1;
  GHSkipWs(S, P);
  if GHCh(S, P) = ']' then
  begin
    P := P + 1;
    Result := True;
    Exit;
  end;
  repeat
    GHSkipWs(S, P);
    if GHCh(S, P) = '{' then
    begin
      if not GHParseAsset(S, P, R) then Exit;
    end
    else if not GHSkipValue(S, P) then
      Exit;
    if not GHAfterValue(S, P, ']', Last) then Exit;
  until Last;
  Result := True;
end;

// Odpowiedź releases/latest → R. False przy niepoprawnym JSON.
function GHParseRelease(const S: String; var R: TGHRelease): Boolean;
var
  P: Integer;
  Key: String;
  Last: Boolean;
begin
  Result := False;
  R.Tag := '';
  R.Draft := False;
  R.Prerelease := False;
  R.TagCount := 0;
  SetArrayLength(R.AssetNames, 0);
  SetArrayLength(R.AssetSizes, 0);
  P := 1;
  // BOM UTF-8 po dekodowaniu
  if GHCh(S, P) = #$FEFF then P := P + 1;
  GHSkipWs(S, P);
  if GHCh(S, P) <> '{' then Exit;
  P := P + 1;
  GHSkipWs(S, P);
  if GHCh(S, P) = '}' then
    P := P + 1
  else
    repeat
      if not GHReadKey(S, P, Key) then Exit;
      if Key = 'tag_name' then
      begin
        R.TagCount := R.TagCount + 1;
        if GHCh(S, P) = '"' then
        begin
          if not GHReadStr(S, P, True, R.Tag) then Exit;
        end
        else if not GHSkipValue(S, P) then
          Exit;
      end
      else if Key = 'draft' then
      begin
        if not GHReadBool(S, P, R.Draft) then Exit;
      end
      else if Key = 'prerelease' then
      begin
        if not GHReadBool(S, P, R.Prerelease) then Exit;
      end
      else if Key = 'assets' then
      begin
        if not GHParseAssets(S, P, R) then Exit;
      end
      else if not GHSkipValue(S, P) then
        Exit;
      if not GHAfterValue(S, P, '}', Last) then Exit;
    until Last;
  GHSkipWs(S, P);
  Result := P > Length(S);
end;

// Rozmiar zasobu o nazwie Name (-1, gdy brak albo nazwa występuje dwa razy).
function GHAssetSize(const R: TGHRelease; const Name: String): Int64;
var
  I, Found: Integer;
begin
  Result := -1;
  Found := 0;
  for I := 0 to GetArrayLength(R.AssetNames) - 1 do
    if R.AssetNames[I] = Name then
    begin
      Found := Found + 1;
      Result := R.AssetSizes[I];
    end;
  if Found <> 1 then Result := -1;
end;

function GHInstallerName(const Version: String): String;
begin
  Result := '{#AppName}-' + Version + '-setup.exe';
end;

// Decyzja na podstawie odpowiedzi API: True, gdy jest nowsza wersja stabilna
// z kompletem zasobów. Why – powód (do logu) w obu przypadkach.
function GHDecide(const Json, Builtin: String; var Version: String;
  var SetupSize, SumsSize: Int64; var Why: String): Boolean;
var
  R: TGHRelease;
  Cmp: Integer;
begin
  Result := False;
  Version := '';
  SetupSize := -1;
  SumsSize := -1;
  if not GHParseRelease(Json, R) then begin Why := 'niepoprawny JSON'; Exit; end;
  if R.TagCount <> 1 then begin Why := 'brak albo powtórzony tag_name'; Exit; end;
  if R.Draft then begin Why := 'szkic'; Exit; end;
  if R.Prerelease then begin Why := 'pre-release'; Exit; end;
  if not GHVersionFromTag(R.Tag, Version) then begin Why := 'znacznik spoza vX.Y.Z: ' + R.Tag; Exit; end;
  if not GHCompareVersions(Version, Builtin, Cmp) then begin Why := 'nie można porównać z ' + Builtin; Exit; end;
  if Cmp <= 0 then begin Why := 'wersja ' + Version + ' nie jest nowsza niż ' + Builtin; Exit; end;
  SetupSize := GHAssetSize(R, GHInstallerName(Version));
  SumsSize := GHAssetSize(R, GH_SUMS_NAME);
  if (SetupSize <= 0) or (SetupSize > GH_MAX_SETUP) then begin Why := 'brak albo zły rozmiar ' + GHInstallerName(Version); Exit; end;
  if (SumsSize <= 0) or (SumsSize > GH_MAX_SUMS) then begin Why := 'brak albo zły rozmiar ' + GH_SUMS_NAME; Exit; end;
  Why := 'nowsza wersja ' + Version + ' (wbudowana ' + Builtin + ')';
  Result := True;
end;

// ---------------------------------------------------------------------------
// SHA256SUMS: linie '<64 hex>  <nazwa>' albo '<64 hex> *<nazwa>' (sha256sum).
// Zwraca skrót małymi literami; '' gdy brak wpisu albo sprzeczne wpisy.
// ---------------------------------------------------------------------------
function GHFindSha256(const Sums, Name: String): String;
var
  S, L, H, N: String;
  P, Q: Integer;
begin
  Result := '';
  S := Sums;
  if GHCh(S, 1) = #$FEFF then
    S := Copy(S, 2, Length(S));
  P := 1;
  while P <= Length(S) do
  begin
    Q := P;
    while (Q <= Length(S)) and (S[Q] <> #10) do
      Q := Q + 1;
    L := Copy(S, P, Q - P);
    P := Q + 1;
    if (Length(L) > 0) and (L[Length(L)] = #13) then
      L := Copy(L, 1, Length(L) - 1);
    if (Length(L) >= 67) and (L[65] = ' ') and ((L[66] = ' ') or (L[66] = '*')) then
    begin
      H := Copy(L, 1, 64);
      N := Copy(L, 67, Length(L));
      if GHIsHex(H) and (N = Name) then
      begin
        H := Lowercase(H);
        if (Result <> '') and (Result <> H) then
        begin
          Result := '';
          Exit;
        end;
        Result := H;
      end;
    end;
  end;
end;

// ---------------------------------------------------------------------------
// Zapytanie HTTP z twardym limitem czasu
// ---------------------------------------------------------------------------

// GET Url przez WinHTTP COM (asynchronicznie). True i Body przy HTTP 200.
// Całość (z utworzeniem obiektu COM i Abort) nie dłużej niż LimitMs.
function GHFetch(const Url: String; LimitMs: Integer; var Body: String;
  var Status: Integer; var Why: String): Boolean;
var
  Req: Variant;
  Start: Cardinal;
  Done: Boolean;
  Remaining: Integer;
begin
  Result := False;
  Body := '';
  Status := 0;
  Why := '';
  Start := GHGetTickCount();
  try
    Req := CreateOleObject('WinHttp.WinHttpRequest.5.1');
    // Rozwiązywanie nazwy, połączenie, wysłanie, odbiór (ms).
    Req.SetTimeouts(1000, 1000, 1000, 1500);
    Req.Open('GET', Url, True);
    Req.SetRequestHeader('User-Agent', 'TeacherPlay-Setup/{#AppVersion}');
    Req.SetRequestHeader('Accept', 'application/vnd.github+json');
    Req.SetRequestHeader('X-GitHub-Api-Version', '2022-11-28');
    Req.Send('');
    // Oczekiwanie kończy się GH_ABORT_RESERVE_MS przed limitem, żeby razem
    // z Abort() i zwolnieniem obiektu COM całość nie przekroczyła LimitMs.
    Done := False;
    while not Done do
    begin
      Done := Req.WaitForResponse(0);
      if Done then
        Break;
      Remaining := LimitMs - GH_ABORT_RESERVE_MS - Integer(GHElapsed(Start));
      if Remaining <= 0 then
      begin
        try
          Req.Abort();
        except
        end;
        Req := Unassigned;
        Why := 'przekroczony limit ' + IntToStr(LimitMs) + ' ms';
        Exit;
      end;
      if Remaining > GH_POLL_MS then
        Remaining := GH_POLL_MS;
      GHWait(Remaining);
    end;
    Status := Req.Status;
    if Status <> 200 then
    begin
      if (Status = 403) or (Status = 429) then
        Why := 'HTTP ' + IntToStr(Status) + ' (limit API GitHuba?)'
      else
        Why := 'HTTP ' + IntToStr(Status);
      Exit;
    end;
    Body := Req.ResponseText;
    if Length(Body) > GH_MAX_JSON then
    begin
      Body := '';
      Why := 'odpowiedź za duża';
      Exit;
    end;
    Result := True;
  except
    Why := 'błąd sieci: ' + GHOneLine(GetExceptionMessage);
  end;
  Req := Unassigned;
end;

// ---------------------------------------------------------------------------
// Okno postępu pobierania
// ---------------------------------------------------------------------------

procedure GHSkipClick(Sender: TObject);
begin
  if not GHSkipped then
    GHLog('użytkownik kliknął „Pomiń”');
  GHSkipped := True;
end;

// Zamknięcie okna krzyżykiem = „Pomiń” (okno zostaje do końca pobierania).
procedure GHFormClose(Sender: TObject; var Action: TCloseAction);
begin
  Action := caNone;
  if not GHHasParam('/NOCANCEL') then
    GHSkipClick(Sender);
end;

function GHAddLabel(Form: TSetupForm; const Caption: String; Left, Top, Width: Integer): TNewStaticText;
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

procedure GHSetStatus(const Text: String);
begin
  if GHForm <> nil then
  begin
    GHStatusLbl.Caption := Text;
    GHPump();
  end;
end;

procedure GHShowForm(const Version: String);
var
  Margin, W, Y, BtnW, BtnH: Integer;
  Lbl: TNewStaticText;
  Btn: TNewButton;
begin
  Margin := ScaleX(16);
  BtnH := ScaleY(23);
  GHForm := CreateCustomForm(ScaleX(460), ScaleY(190), False, True);
  GHForm.Caption := FmtMessage(SetupMessage(msgSetupWindowTitle), ['{#AppName}']);
  W := GHForm.ClientWidth - 2 * Margin;
  Y := ScaleY(14);
  Lbl := GHAddLabel(GHForm, FmtMessage(CustomMessage('GHNewerFound'), ['{#AppName}', Version, '{#AppVersion}']), Margin, Y, W);
  Y := Lbl.Top + Lbl.Height + ScaleY(10);
  GHStatusLbl := GHAddLabel(GHForm, CustomMessage('GHDownloading'), Margin, Y, W);
  Y := GHStatusLbl.Top + GHStatusLbl.Height + ScaleY(6);
  GHBar := TNewProgressBar.Create(GHForm);
  GHBar.Parent := GHForm;
  GHBar.Left := Margin;
  GHBar.Top := Y;
  GHBar.Width := W;
  GHBar.Height := ScaleY(16);
  GHBar.Min := 0;
  GHBar.Max := 1000;
  GHBar.Position := 0;
  Y := GHBar.Top + GHBar.Height + ScaleY(4);
  GHSizeLbl := GHAddLabel(GHForm, ' ', Margin, Y, W);
  Y := GHSizeLbl.Top + GHSizeLbl.Height + ScaleY(6);
  if not GHHasParam('/NOCANCEL') then
  begin
    Lbl := GHAddLabel(GHForm, FmtMessage(CustomMessage('GHSkipHint'), ['{#AppVersion}']), Margin, Y, W);
    Btn := TNewButton.Create(GHForm);
    Btn.Parent := GHForm;
    Btn.Caption := CustomMessage('GHSkip');
    BtnW := GHForm.CalculateButtonWidth([Btn.Caption]);
    Btn.Width := BtnW;
    Btn.Height := BtnH;
    Btn.Top := GHForm.ClientHeight - BtnH - ScaleY(12);
    Btn.Left := GHForm.ClientWidth - Margin - BtnW;
    Btn.OnClick := @GHSkipClick;
    GHForm.ActiveControl := Btn;
  end;
  GHForm.OnClose := @GHFormClose;
  GHForm.Show();
  GHPump();
end;

procedure GHCloseForm();
begin
  if GHForm <> nil then
  begin
    GHForm.Hide();
    GHForm.Free();
    GHForm := nil;
    GHPump();
  end;
end;

// Megabajty z jednym miejscem po przecinku (separator jak w deinstalatorze).
function GHMB(Bytes: Int64): String;
var
  Tenths: Int64;
begin
  Tenths := (Bytes * 10 + 524288) div 1048576;
  Result := IntToStr(Tenths div 10) + CustomMessage('UninDecimalSep') + IntToStr(Tenths mod 10);
end;

function GHOnProgress(const Url, FileName: String; const Progress, ProgressMax: Int64): Boolean;
var
  Total: Int64;
begin
  Result := not GHSkipped;
  if (Progress > GHByteLimit) or (ProgressMax > GHByteLimit) then
  begin
    GHLog('pobierany plik większy niż oczekiwano (' + IntToStr(Progress) + '/' +
      IntToStr(ProgressMax) + ' B, limit ' + IntToStr(GHByteLimit) + ')');
    Result := False;
  end;
  if GHForm <> nil then
  begin
    Total := GHExpected;
    if Total <= 0 then Total := ProgressMax;
    if Total > 0 then
    begin
      if Progress >= Total then
        GHBar.Position := 1000
      else
        GHBar.Position := Integer((Progress * 1000) div Total);
      GHSizeLbl.Caption := FmtMessage(CustomMessage('GHProgress'), [GHMB(Progress), GHMB(Total)]);
    end;
    GHPump();
  end;
end;

// Pobranie Url do {tmp}\Name (limit MaxBytes, opcjonalnie wymagany SHA-256).
function GHDownload(const Url, Name, Sha256: String; MaxBytes, Expected: Int64; var Why: String): Boolean;
begin
  Result := False;
  GHByteLimit := MaxBytes;
  GHExpected := Expected;
  try
    DownloadTemporaryFile(Url, Name, Sha256, @GHOnProgress);
    Result := True;
  except
    if GHSkipped then
      Why := 'pominięte przez użytkownika'
    else
      Why := 'pobieranie ' + Name + ': ' + GHOneLine(GetExceptionMessage);
  end;
end;

// ---------------------------------------------------------------------------
// Weryfikacja pobranego instalatora
// ---------------------------------------------------------------------------

// Otwarcie pliku z blokadą zapisu i usunięcia (do końca procesu).
function GHLockFile(const FileName: String): Boolean;
begin
  GHLockHandle := GHCreateFile(FileName, GH_GENERIC_READ, GH_FILE_SHARE_READ, 0, GH_OPEN_EXISTING, 0, 0);
  Result := GHLockHandle <> GH_INVALID_HANDLE;
  if not Result then
    GHLockHandle := 0;
end;

procedure GHUnlockFile();
begin
  if GHLockHandle <> 0 then
  begin
    GHCloseHandle(GHLockHandle);
    GHLockHandle := 0;
  end;
end;

function GHPsQuote(const S: String): String;
begin
  Result := S;
  StringChangeEx(Result, '''', '''''', True);
  Result := '''' + Result + '''';
end;

// Rozbicie po '|' (najwyżej MaxParts części; ostatnia zawiera resztę).
function GHSplit(const S: String; MaxParts: Integer): TArrayOfString;
var
  P, N: Integer;
  Rest: String;
begin
  SetArrayLength(Result, 0);
  Rest := S;
  N := 0;
  while True do
  begin
    SetArrayLength(Result, N + 1);
    P := Pos('|', Rest);
    if (P = 0) or (N = MaxParts - 1) then
    begin
      Result[N] := Rest;
      Exit;
    end;
    Result[N] := Copy(Rest, 1, P - 1);
    Rest := Copy(Rest, P + 1, Length(Rest));
    N := N + 1;
  end;
end;

// Funkcje PowerShell porównania wydawców (D2 w docs\review-faza7.md):
//   TPO $c      – organizacja urzędu wystawcy (O= z DN wystawcy; bez O= – cały DN);
//   TPSame $a $b – 1, gdy oba certyfikaty mają ten sam niepusty Subject DN i tę samą
//                  organizację wystawcy (ten sam DN od innego urzędu = 0).
// Osobno, żeby uprząż testowa sprawdzała dokładnie ten tekst.
function GHPsPublisherFns(): String;
begin
  Result :=
    'function TPO($c){$o=@($c.IssuerName.Format($true) -split ''\r?\n'' | ForEach-Object {$_.Trim()} | Where-Object {$_ -clike ''O=*''});' +
    'if($o.Count){$o -join '';''}else{$c.Issuer}};' +
    'function TPSame($a,$b){if((-not $a) -or (-not $b) -or ($a.Subject -eq '''')){return 0};' +
    'if(($a.Subject -ceq $b.Subject) -and ((TPO $a) -ceq (TPO $b))){1}else{0}};';
end;

// Podpis Authenticode NewFile względem RefFile (bieżący instalator).
// Reguła w nagłówku pliku. Why – opis do logu.
function GHCheckSignature(const NewFile, RefFile: String; var Why: String): Boolean;
var
  Script, Params, Line, RefStatus, NewStatus, Thumb, Subject: String;
  Code, I: Integer;
  Output: TExecOutput;
  Parts: TArrayOfString;
  Same: Boolean;
begin
  Result := False;
  Line := '';
  Script :=
    '$ErrorActionPreference=''Stop'';' +
    '$r=Get-AuthenticodeSignature -LiteralPath ' + GHPsQuote(RefFile) + ';' +
    '$n=Get-AuthenticodeSignature -LiteralPath ' + GHPsQuote(NewFile) + ';' +
    GHPsPublisherFns() +
    '$ns='''';$nt='''';' +
    'if($n.SignerCertificate){$ns=$n.SignerCertificate.Subject;$nt=$n.SignerCertificate.Thumbprint};' +
    '$same=TPSame $r.SignerCertificate $n.SignerCertificate;' +
    'Write-Output (''TPSIG|''+$r.Status+''|''+$n.Status+''|''+$same+''|''+$nt+''|''+$ns)';
  Params := '-NoLogo -NoProfile -NonInteractive -Command "' + Script + '"';
  try
    if not ExecAndCaptureOutput(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
         Params, '', SW_SHOWNORMAL, ewWaitUntilTerminated, Code, Output) then
    begin
      Why := 'nie można uruchomić PowerShell: ' + SysErrorMessage(Code);
      Exit;
    end;
  except
    Why := 'PowerShell: ' + GetExceptionMessage;
    Exit;
  end;
  for I := 0 to GetArrayLength(Output.StdOut) - 1 do
    if Copy(Output.StdOut[I], 1, 6) = 'TPSIG|' then
      Line := Output.StdOut[I];
  if (Code <> 0) or (Line = '') then
  begin
    Why := 'PowerShell zakończył się kodem ' + IntToStr(Code) + ' bez wyniku';
    for I := 0 to GetArrayLength(Output.StdErr) - 1 do
      if I < 5 then GHLog('  stderr: ' + Output.StdErr[I]);
    Exit;
  end;
  Parts := GHSplit(Line, 6);
  if GetArrayLength(Parts) <> 6 then
  begin
    Why := 'nieczytelny wynik: ' + Line;
    Exit;
  end;
  RefStatus := Parts[1];
  NewStatus := Parts[2];
  Same := Parts[3] = '1';
  Thumb := Parts[4];
  Subject := Parts[5];
  GHLog('podpis bieżącego: ' + RefStatus + ', nowego: ' + NewStatus + ', ' + Subject + ' [' + Thumb + ']');
  if NewStatus <> 'Valid' then
  begin
    Why := 'nowy instalator bez ważnego, zaufanego podpisu (' + NewStatus + ')';
    Exit;
  end;
  if RefStatus = 'Valid' then
  begin
    if not Same then
    begin
      Why := 'inny wydawca (Subject DN albo organizacja urzędu wystawcy) niż bieżący instalator';
      Exit;
    end;
    Why := 'podpis ważny, ten sam wydawca';
  end
  else if RefStatus = 'NotSigned' then
    Why := 'bieżący instalator niepodpisany (build deweloperski) – wystarcza ważny, zaufany podpis'
  else
  begin
    Why := 'podpis bieżącego instalatora nieważny (' + RefStatus + ')';
    Exit;
  end;
  Result := True;
end;

// Pełna weryfikacja pobranego instalatora (przy zablokowanym pliku).
function GHVerifyInstaller(const FileName, RefFile, Sha256, Version: String;
  Size: Int64; var Why: String): Boolean;
var
  ActualSize: Int64;
  FileVer, Hash: String;
begin
  Result := False;
  if not FileSize64(FileName, ActualSize) or (ActualSize <> Size) then
  begin
    Why := 'rozmiar różny od podanego w API (' + IntToStr(Size) + ' B)';
    Exit;
  end;
  try
    Hash := GetSHA256OfFile(FileName);
  except
    Why := 'SHA-256: ' + GetExceptionMessage;
    Exit;
  end;
  if Lowercase(Hash) <> Lowercase(Sha256) then
  begin
    Why := 'SHA-256 różny od SHA256SUMS';
    Exit;
  end;
  if not GetVersionNumbersString(FileName, FileVer) or (FileVer <> Version + '.0') then
  begin
    Why := 'wersja pliku ' + FileVer + ' różna od ' + Version + '.0';
    Exit;
  end;
  Result := GHCheckSignature(FileName, RefFile, Why);
end;

// ---------------------------------------------------------------------------
// Parametry i uruchomienie nowego instalatora
// ---------------------------------------------------------------------------

function GHInList(const U: String; const List: array of String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 0 to GetArrayLength(List) - 1 do
    if U = List[I] then
    begin
      Result := True;
      Exit;
    end;
end;

// Log nowego instalatora obok bieżącego: x.log → x-<wersja>.log.
function GHChildLog(const LogFile, Version: String): String;
var
  Ext: String;
begin
  Ext := ExtractFileExt(LogFile);
  Result := Copy(LogFile, 1, Length(LogFile) - Length(Ext)) + '-' + Version + Ext;
end;

function GHChildParams(const Version: String): String;
var
  I, Eq: Integer;
  P, U, Name, Value: String;
begin
  Result := '/TPNOCHECK /LANG=' + ActiveLanguage;
  if IsAdminInstallMode then
    Result := Result + ' /ALLUSERS'
  else
    Result := Result + ' /CURRENTUSER';
  for I := 1 to ParamCount do
  begin
    P := ParamStr(I);
    U := Uppercase(P);
    Eq := Pos('=', P);
    if GHInList(U, ['/SILENT', '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NOCANCEL',
         '/NORESTART', '/SP-', '/NOSTYLE', '/NOICONS', '/LOG',
         '/CLOSEAPPLICATIONS', '/NOCLOSEAPPLICATIONS', '/FORCECLOSEAPPLICATIONS',
         '/NOFORCECLOSEAPPLICATIONS', '/LOGCLOSEAPPLICATIONS', '/RESTARTAPPLICATIONS',
         '/NORESTARTAPPLICATIONS', '/REDIRECTIONGUARD', '/NOREDIRECTIONGUARD']) then
      Result := Result + ' ' + U
    else if Eq > 1 then
    begin
      Name := Uppercase(Copy(P, 1, Eq));
      Value := Copy(P, Eq + 1, Length(P));
      if GHInList(Name, ['/LOG=', '/DIR=', '/GROUP=', '/TASKS=', '/MERGETASKS=',
           '/COMPONENTS=', '/TYPE=', '/LOADINF=', '/SAVEINF=', '/RESTARTEXITCODE=']) and
         (Pos('"', Value) = 0) then
      begin
        if Name = '/LOG=' then
        begin
          if Value = '' then
          begin
            Result := Result + ' /LOG';
            Continue;
          end;
          Value := GHChildLog(Value, Version);
        end;
        Result := Result + ' ' + Name + '"' + Value + '"';
      end;
    end;
  end;
end;

// Sprzątanie i zakończenie procesu z kodem nowego instalatora.
procedure GHFinish(ExitCode: Integer);
begin
  GHUnlockFile();
  DelTree(ExpandConstant('{tmp}'), True, True, True);
  GHLog('koniec bieżącego instalatora, kod wyjścia ' + IntToStr(ExitCode));
  GHExitProcess(ExitCode);
end;

// ---------------------------------------------------------------------------
// Główna procedura
// ---------------------------------------------------------------------------

// True = nowy instalator zakończył pracę (ExitCode = jego kod); False = instaluj
// wbudowaną wersję.
function GHTrySwitch(var ExitCode: Integer): Boolean;
var
  Json, Why, Version, Name, Tag, SumsFile, SetupFile, Sha, Params: String;
  Raw: AnsiString;
  Status: Integer;
  SetupSize, SumsSize: Int64;
  Start: Cardinal;
begin
  Result := False;
  ExitCode := 0;
  Start := GHGetTickCount();
  if not GHFetch('{#GHApiUrl}', GH_LIMIT_MS, Json, Status, Why) then
  begin
    GHLog('brak informacji o wydaniu (' + Why + ', ' + IntToStr(GHElapsed(Start)) + ' ms) – instalacja wbudowanej wersji {#AppVersion}');
    Exit;
  end;
  GHLog('odpowiedź API po ' + IntToStr(GHElapsed(Start)) + ' ms');
  if not GHDecide(Json, '{#AppVersion}', Version, SetupSize, SumsSize, Why) then
  begin
    GHLog(Why + ' – instalacja wbudowanej wersji {#AppVersion}');
    Exit;
  end;
  GHLog(Why);
  Tag := 'v' + Version;
  Name := GHInstallerName(Version);
  SumsFile := ExpandConstant('{tmp}\') + GH_SUMS_NAME;
  SetupFile := ExpandConstant('{tmp}\') + Name;
  GHSkipped := False;
  if not GHHasParam('/VERYSILENT') then
    GHShowForm(Version);
  try
    if not GHDownload('{#GHDownloadBase}' + Tag + '/' + GH_SUMS_NAME, GH_SUMS_NAME, '',
         GH_MAX_SUMS, SumsSize, Why) then
    begin
      GHLog(Why + ' – instalacja wbudowanej wersji');
      Exit;
    end;
    Sha := '';
    if LoadStringFromFile(SumsFile, Raw) and (Length(Raw) <= GH_MAX_SUMS) then
      Sha := GHFindSha256(UTF8Decode(Raw), Name);
    if Sha = '' then
    begin
      GHLog('brak jednoznacznego wpisu ' + Name + ' w ' + GH_SUMS_NAME + ' – instalacja wbudowanej wersji');
      Exit;
    end;
    if not GHDownload('{#GHDownloadBase}' + Tag + '/' + Name, Name, Sha,
         SetupSize, SetupSize, Why) then
    begin
      GHLog(Why + ' – instalacja wbudowanej wersji');
      Exit;
    end;
    if GHSkipped then
    begin
      GHLog('pominięte przez użytkownika – instalacja wbudowanej wersji');
      Exit;
    end;
    GHSetStatus(CustomMessage('GHVerifying'));
    if not GHLockFile(SetupFile) then
    begin
      GHLog('nie można zablokować ' + SetupFile + ' – instalacja wbudowanej wersji');
      Exit;
    end;
    if not GHVerifyInstaller(SetupFile, ExpandConstant('{srcexe}'), Sha, Version, SetupSize, Why) then
    begin
      GHLog('weryfikacja nieudana: ' + Why + ' – pobrany plik NIE zostanie uruchomiony, instalacja wbudowanej wersji');
      GHUnlockFile();
      DeleteFile(SetupFile);
      Exit;
    end;
    GHLog('weryfikacja: ' + Why);
    if GHSkipped then
    begin
      GHLog('pominięte przez użytkownika – instalacja wbudowanej wersji');
      GHUnlockFile();
      Exit;
    end;
    GHSetStatus(FmtMessage(CustomMessage('GHStarting'), [Version]));
    Params := GHChildParams(Version);
    GHLog('uruchamianie ' + SetupFile + ' ' + Params);
    GHCloseForm();
    if not Exec(SetupFile, Params, '', SW_SHOWNORMAL, ewWaitUntilTerminated, ExitCode) then
    begin
      GHLog('nie można uruchomić nowego instalatora: ' + SysErrorMessage(ExitCode) + ' – instalacja wbudowanej wersji');
      GHUnlockFile();
      ExitCode := 0;
      Exit;
    end;
    GHLog('nowy instalator zakończył się kodem ' + IntToStr(ExitCode));
    Result := True;
  finally
    GHCloseForm();
  end;
end;

<event('InitializeSetup')>
function GHInitializeSetup(): Boolean;
var
  ExitCode: Integer;
begin
  Result := True;
  if GHHasParam('/TPNOCHECK') then
  begin
    GHLog('/TPNOCHECK – bez sprawdzania nowszej wersji');
    Exit;
  end;
  try
    if GHTrySwitch(ExitCode) then
      GHFinish(ExitCode);
  except
    GHLog('wyjątek: ' + GetExceptionMessage + ' – instalacja wbudowanej wersji');
    GHCloseForm();
  end;
  GHUnlockFile();
end;
