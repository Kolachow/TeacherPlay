; Własne komunikaty instalatora TeacherPlay – polski.
; Klucze muszą być identyczne we wszystkich 6 plikach (pl, en, es, it, fr, de).
[CustomMessages]
AppComment=Odtwarzacz nagrań do lekcji języków obcych
StateWriteFailed=Nie udało się zapisać pliku %1 (kod błędu %2). Program odtworzy stan przy pierwszym uruchomieniu.
StateDirUnsafe=Nie można bezpiecznie przygotować folderu %1. Instalacja została przerwana. Zamknij programy, które mogą używać tego folderu, i uruchom instalator ponownie.
FloorDowngrade=Na tym komputerze jest już TeacherPlay, który wymaga wersji %1 lub nowszej. Ten instalator zawiera starszą wersję %2. Aby zainstalować starszą wersję, najpierw odinstaluj program.
; Strona deinstalacji (include\uninstall.iss).
UninFormTitle=Odinstalowywanie programu %1
UninFormIntro=Program zostanie usunięty z tego komputera. Wybierz, czy usunąć także nagrania i ustawienia.
UninAudio=Usuń pliki dźwiękowe skopiowane do programu
UninAudioInfo=Biblioteka nagrań: liczba plików %1, rozmiar %2 MB.
UninAudioInfoAll=Biblioteki nagrań wszystkich użytkowników: liczba plików %1, rozmiar %2 MB.
UninConfig=Usuń moje ustawienia i playlisty z tego komputera
UninConfigAll=Usuń ustawienia i playlisty wszystkich użytkowników
UninConfigInfo=Baza programu: playlisty, ustawienia i kopie zapasowe.
UninKeepNote=Niezaznaczone elementy zostaną w folderze %1.
UninSharedNote=Na tym komputerze jest też instalacja TeacherPlay dla wszystkich użytkowników, która korzysta z tych samych danych, dlatego pola są domyślnie odznaczone.
UninButton=&Odinstaluj
UninAppRunning=Program TeacherPlay jest uruchomiony. Zamknij go (także na innych kontach użytkowników) i kliknij „Ponów”.%n%nJeśli klikniesz „Ignoruj”, część plików może nie zostać usunięta.
UninDecimalSep=,
UninReadmeTitle=TeacherPlay – biblioteka nagrań
UninReadme1=Ten folder zawiera pliki dźwiękowe skopiowane do programu TeacherPlay. Został zachowany przy odinstalowaniu programu (%1) zgodnie z Twoim wyborem.
UninReadme2=Nazwy plików to sumy kontrolne SHA-256 ich zawartości, a rozszerzenie oznacza format (np. .mp3, .wav). Pliki można otworzyć w dowolnym odtwarzaczu.
UninReadme3=Oryginalne nazwy plików i playlisty były zapisane w ustawieniach programu, które zostały usunięte.
UninReadme4=Gdy pliki nie będą już potrzebne, możesz usunąć cały folder TeacherPlay.
; Sprawdzenie nowszej wersji na GitHubie (include\github-check.iss).
GHNewerFound=Dostępna jest nowsza wersja programu %1: %2 (ten instalator zawiera wersję %3).
GHDownloading=Pobieranie instalatora nowszej wersji...
GHProgress=%1 MB z %2 MB
GHVerifying=Sprawdzanie sumy kontrolnej i podpisu cyfrowego...
GHStarting=Uruchamianie instalatora wersji %1...
GHSkip=&Pomiń
GHSkipHint=Kliknij „Pomiń”, aby zamiast tego zainstalować wersję %1 z tego instalatora.
