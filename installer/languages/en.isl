; TeacherPlay installer custom messages – en.
; Keys must be identical in all 6 files (pl, en, es, it, fr, de).

[CustomMessages]
AppComment=Audio player for foreign language lessons
StateWriteFailed=Could not write file %1 (error code %2). The program will rebuild its state on first start.
StateDirUnsafe=Setup could not safely prepare the folder %1 and was stopped. Close any programs that may be using this folder and run Setup again.
FloorDowngrade=TeacherPlay is already installed on this computer and requires version %1 or newer. This Setup contains the older version %2. To install an older version, uninstall the program first.
; Uninstall page (include\uninstall.iss).
UninFormTitle=Uninstalling %1
UninFormIntro=The program will be removed from this computer. Choose whether to remove recordings and settings as well.
UninAudio=Remove audio files copied into the program
UninAudioInfo=Recording library: %1 files, %2 MB.
UninAudioInfoAll=Recording libraries of all users: %1 files, %2 MB.
UninConfig=Remove my settings and playlists from this computer
UninConfigAll=Remove settings and playlists of all users
UninConfigInfo=Program database: playlists, settings and backups.
UninKeepNote=Unchecked items will stay in the folder %1.
UninSharedNote=TeacherPlay is also installed for all users on this computer and uses the same data, so these boxes are unchecked by default.
UninButton=&Uninstall
UninAppRunning=TeacherPlay is running. Close it (also in other user accounts) and click Retry.%n%nIf you click Ignore, some files may not be removed.
UninDecimalSep=.
UninReadmeTitle=TeacherPlay – recording library
UninReadme1=This folder contains audio files copied into TeacherPlay. It was kept when the program was uninstalled (%1), as you chose.
UninReadme2=File names are SHA-256 checksums of their contents, and the extension shows the format (e.g. .mp3, .wav). The files can be opened in any audio player.
UninReadme3=The original file names and playlists were stored in the program settings, which have been removed.
UninReadme4=When you no longer need these files, you can delete the whole TeacherPlay folder.
; Sprawdzenie nowszej wersji na GitHubie (include\github-check.iss).
GHNewerFound=A newer version of %1 is available: %2 (this installer contains version %3).
GHDownloading=Downloading the installer for the newer version...
GHProgress=%1 MB of %2 MB
GHVerifying=Checking the checksum and digital signature...
GHStarting=Starting the installer for version %1...
GHSkip=&Skip
GHSkipHint=Click Skip to install version %1 from this installer instead.
