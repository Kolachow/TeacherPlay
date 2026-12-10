# TeacherPlay

**English** · [Polski](docs/user/README.pl.md) · [Español](docs/user/README.es.md) · [Italiano](docs/user/README.it.md) · [Français](docs/user/README.fr.md) · [Deutsch](docs/user/README.de.md)

TeacherPlay is an audio player for foreign language lessons (Windows 10 and 11, 64-bit). It finds the pauses in a recording, shows them on the waveform and lets you shorten, lengthen or skip them. Files: **MP3, WAV, OGG, FLAC, M4A/AAC, WMA**. Audio only – video files are not supported.

## Installing and first start
1. Run the installer `TeacherPlay-<version>-setup.exe` and choose a language.
2. Install just for you (no administrator rights needed) or for all users of the computer (needs an administrator).
3. Start the program from the TeacherPlay shortcut on the desktop or in the Start menu.

The program uses the language chosen in the installer. You can change it in **Settings → Appearance → Language** (instantly, no restart). When you close the program it remembers where you were and opens the same recording, position and view next time.

## Everyday use
- **Adding recordings:** **+ Add** (Ctrl+O) or drag files into the window. The program copies recordings into its own library, so you can move the originals later.
- **Waveform:** sound and pauses have different colours. Click = go to that point. Ctrl+mouse wheel = zoom, wheel or drag = scroll. Right click = menu.
- **Pauses:** the length of each fragment is shown under the waveform. Click a pause length and type a new one (e.g. `2.5` or `1:05`, at most 10 min), then press Enter. A longer pause gets extra silence, a shorter one is cut. **×** skips the pause during playback (click again to bring it back). In the menu: **Change length…**, **Restore original length**. The source file is never changed.
- **Pause detection:** the **Silence threshold** slider (higher = more pauses) and **Min. silence** (the shortest silence that counts as a pause).
- **Detail line:** double-click a fragment (or **Show in detail line** in the menu) to show it across the full width. Click = new marker with a label (e.g. “Task 2a”), drag = move, right click = label, colour, delete. Markers also appear as thin lines on the waveform. **Close** hides the line.
- **Tempo:** from 0.25× to 2.0× in steps of 0.25×, without changing the pitch.
- **Auto split:** **Detect parts** (Ctrl+D) opens the **Parts preview**. Set **Gap between parts ≥** and **Min. part**, then **Apply** or **Cancel**. You get markers “Part 1, 2…”; your own markers stay. One Ctrl+Z undoes the whole split.
- **Playlists:** each playlist has its own copy of your changes (pauses, markers, names). Your first change creates “My playlist”. **Save as…** makes a new playlist from the file list. Right click a file → **Send to playlist**. **Import** / **Export** saves a playlist as a `.tpplaylist` file – **Changes only** or **With recordings** (to move it to another computer).
- **Undo:** **Undo** / **Redo** (↶ ↷ buttons, Ctrl+Z / Ctrl+Y). The button tooltip says what will be undone.

## Layouts and themes
**Settings → Appearance**:
- **Window layout:** **Classic** (files and playlists at the top), **Studio** (side panel with tabs, tall waveform; for wide screens), **Lesson** (big waveform and buttons, lists under “☰”, no editing tools – best with a remote). Changing the layout keeps the recording and position.
- **Mode:** **Light**, **Dark**, **System**. **Theme:** **Ruby**, **Sapphire**, **Emerald**, **Amethyst**, **Citrine**, **Onyx**.

## Keyboard shortcuts and remote
| Action | Keyboard | Remote |
|---|---|---|
| Play / Pause | Space | B, `.`, F5, Shift+F5 |
| Skip pause | Enter | PageDown |
| Previous part (previous fragment with sound) | Backspace | PageUp |
| Skip track (next fragment with sound) | Ctrl+Enter | |
| Back / forward 5 · 10 · 30 s | ← → · Shift+← → · Alt+← → | |
| To the start of the recording | Home | |
| Previous / next recording | Ctrl+← / Ctrl+→ | |
| Slower / faster (0.25×) | [ / ] | |
| Undo / Redo | Ctrl+Z / Ctrl+Y | |
| Zoom waveform in / out | Ctrl+= / Ctrl+− | |
| Add files · Detect parts | Ctrl+O · Ctrl+D | |

A presentation remote works out of the box, because it sends ordinary keys. Shortcuts do not work while you type in a text field. In the **Lesson** layout, undo and **Detect parts** are turned off. You can change the remote keys in **Settings → Controls → Remote control keys** (**Add key**, **Restore defaults**). There you also choose whether **Skip ±5/10/30 s counted in** uses **playback time (after pause changes)** or **original recording time**.

## Updates
At start the program checks for a new version and downloads it in the background. The new version runs from the next start, so a lesson is never interrupted. A message at the top of the window offers **Go back to the previous version** (also in **Settings → Updates**). After going back, automatic updates are off (the version is “pinned”) and a small message about the new version with an **Install** button appears at each start. You can turn them on again with **Install updates automatically**. If a new version fails to start, the program goes back to the previous one by itself. Updates work only when the program was installed with the installer. If TeacherPlay is installed for all users, only an administrator can turn automatic updates on or off.

## Uninstalling
Uninstall TeacherPlay in Windows settings (Apps). A window with two boxes appears, both ticked:
- **Remove audio files copied into the program**
- **Remove my settings and playlists from this computer**

Both ticked = the program is removed without a trace. An unticked box keeps that data on the computer: only the recordings (with a `README.txt` file) or the playlists and settings. Your original files (the ones you added recordings from) are not touched. A silent uninstall (`/SILENT`, `/VERYSILENT`) removes everything; `/KEEPAUDIO` keeps the recordings, `/KEEPCONFIG` keeps settings and playlists.

## Data and licence
All data is in the folder `%APPDATA%\TeacherPlay` (recording library, playlists, settings, backups from before updates). Updates and reinstalling do not delete it. TeacherPlay is free software under the GPL-3.0-or-later licence ([LICENSE](LICENSE)). The program graphics are under CC BY-SA 4.0. Licences of the libraries used are in `THIRD-PARTY-NOTICES.txt` in the program folder.

## For developers
Rust stable, Windows 10/11 x64. Everything for development lives on drive D (see [PLAN.md](PLAN.md) §3.6).
```powershell
. .\scripts\dev-env.ps1        # development environment on drive D
.\scripts\check-dev-env.ps1
cargo run -p tp-app
cargo test --workspace
```
Release build, signing and publishing: `scripts\build-release.ps1`, `sign.ps1`, `publish.ps1` (run by the author). Plan: [PLAN.md](PLAN.md), progress: [PROGRESS.md](PROGRESS.md). Licence: GPL-3.0-or-later. Repository: Kolachow/TeacherPlay.
