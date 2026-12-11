# TeacherPlay – UI texts (English).
# Every key must exist in all 6 files (test in tp-i18n).

## Main window
app-empty-hint = Open an audio file or drag it into the window.
app-analyzing = Analysing recording: { $name }…
app-file-filter = Audio files
app-default-playlist = My playlist

## Errors
err-video-not-supported = Only audio files are supported.
err-unsupported-format = Unsupported file format: { $ext }
err-open-file = Could not open the file: { $error }
err-file-dialog = Could not open the file window. Details are in the program log.
err-see-log = details are in the program log
err-data = Program data error: { $error }
err-edit = Could not save the change: { $error }

## Waveform and lengths below it
wf-seconds = { $value } s
wf-hint-edit-length = Click to enter a new pause length
wf-hint-original-length = Original length: { $value }
wf-hint-skip = Skip this pause during playback
wf-hint-unskip = This pause is skipped – click to restore it
wf-invalid-length = Enter the length in seconds, e.g. 2.5 (at most 10 min)
wf-menu-skip = Skip pause
wf-menu-unskip = Restore pause
wf-menu-edit-length = Change length…
wf-menu-restore = Restore original length

## Detail line and markers
detail-close = Close
detail-hint-marker = Drag to move · click to go there · right-click: label, color, delete
detail-marker-default = Marker { $number }
detail-label-empty = The marker label cannot be empty
detail-menu-edit-label = Edit label…
detail-menu-color = Color:
detail-color-default = Theme default color
detail-color-pick = Use this color
detail-menu-seek = Go to marker
detail-menu-delete = Delete marker

## Control bar (actions, tooltips)
act-open-file = Open file…
act-play = Play
act-pause = Pause
act-to-start = Go to start of recording
act-prev-file = Previous recording
act-next-file = Next recording
act-seek-back-30 = Back 30 s
act-seek-back-10 = Back 10 s
act-seek-back-5 = Back 5 s
act-seek-fwd-5 = Forward 5 s
act-seek-fwd-10 = Forward 10 s
act-seek-fwd-30 = Forward 30 s
act-skip-pause = Skip pause
act-skip-track = Skip track
act-prev-part = Previous part
act-tempo-down = Slower (−0.25×)
act-tempo-up = Faster (+0.25×)
act-undo = Undo
act-redo = Redo
act-zoom-in = Zoom in on waveform
act-zoom-out = Zoom out on waveform
act-detect-parts = Detect parts
tip-remote = remote: { $keys }
tip-history = { $action }: { $what }
key-space = Space
ctl-tempo = Tempo
ctl-tempo-tip = Playback speed 0.25×–2.0× (pitch does not change)
ctl-silence-threshold = Silence threshold
ctl-silence-threshold-tip = Level below the loud parts at which sound counts as silence. Higher = more pauses.
ctl-silence-min = Min. silence
ctl-silence-min-tip = Shortest silence that counts as a pause

## Panel placeholders (to be replaced by the file and playlist panels)

## Change descriptions in undo / redo tooltips
history-pause-length = pause length change
history-pause-skip = pause skip
history-pause-restore = pause restore
history-marker-add = marker added
history-marker-edit = marker changed
history-marker-remove = marker removed
history-auto-split = split into parts
history-item-add = file added to playlist
history-item-remove = file removed from playlist
history-item-move = file moved
history-item-rename = file renamed
history-send-to-playlist = sent to playlist
history-playlist-rename = playlist renamed
history-batch = batch changes

## Panels: files and playlists
pnl-files-title = Loaded files
pnl-add = + Add
pnl-add-tip = Add audio files (Ctrl+O)
pnl-add-title = Add audio files
pnl-files-empty = No files yet. Click "+ Add" or drag audio files into the window.
pnl-playlists-title = Playlists
pnl-playlists-empty = No playlists yet. Change a pause or use "Save as…".
pnl-save-as = Save as…
pnl-save-as-tip = Create a new playlist from the files in the list (with their changes)
pnl-import = Import
pnl-import-tip = Import a playlist from a .tpplaylist file
pnl-import-title = Import playlist
pnl-export = Export
pnl-export-tip = Export the open playlist to a .tpplaylist file
pnl-export-title = Export playlist
pnl-playlist-filter = TeacherPlay playlists

## Context menus
pnl-menu-open = Open
pnl-menu-send = Send to playlist
pnl-menu-new-playlist = New playlist…
pnl-menu-rename = Rename…
pnl-menu-up = Move up
pnl-menu-down = Move down
pnl-menu-remove-list = Remove from list
pnl-menu-remove-library = Remove from library…
pnl-menu-export = Export…
pnl-menu-pl-delete = Delete…

## Dialogs
pnl-dlg-ok = OK
pnl-dlg-cancel = Cancel
pnl-dlg-saveas-title = Save as new playlist
pnl-dlg-newpl-title = New playlist
pnl-dlg-rename-pl-title = Rename playlist
pnl-dlg-rename-file-title = Rename file
pnl-dlg-rename-file-hint = Empty name restores the file name.
pnl-dlg-delete-title = Delete playlist
pnl-dlg-delete-text = Delete the playlist “{ $name }” with { $count ->
         [one] { $count } file
        *[other] { $count } files
    }? Its changes and undo history will be lost. This cannot be undone.
pnl-dlg-delete-confirm = Delete
pnl-dlg-remove-title = Remove from library
pnl-dlg-remove-text = Remove "{ $name }" from the library? The stored copy of the recording and its analysis will be deleted.
pnl-dlg-remove-history = The undo history refers to this recording. Removing it clears the undo history of all playlists.
pnl-dlg-remove-confirm = Remove
pnl-dlg-remove-in-line = The recording is used in { $lines ->
        [one] the detail line
       *[other] the detail lines of { $lines } playlists
    }. Those parts will show “recording missing” and will not play.
pnl-dlg-remove-in-lists = The recording is used in { $lists ->
        [one] { $lists } saved fragment list
       *[other] { $lists } saved fragment lists
    }. Those parts will show “recording missing” and will not play.
pnl-dlg-remove-in-line-lists = The recording is used in { $lines ->
        [one] the detail line
       *[other] the detail lines of { $lines } playlists
    } and in { $lists ->
        [one] { $lists } saved fragment list
       *[other] { $lists } saved fragment lists
    }. Those parts will show “recording missing” and will not play.
pnl-dlg-remove-anyway = Remove anyway
pnl-dlg-export-title = Export playlist
pnl-dlg-export-text = What should the file contain?
pnl-dlg-export-mods = Changes only
pnl-dlg-export-full = With recordings

## Messages
pnl-sent = Sent to playlist "{ $name }".
pnl-exported = Exported the playlist “{ $name }” ({ $count ->
         [one] { $count } file
        *[other] { $count } files
    }).
pnl-exported-missing = Exported the playlist “{ $name }” ({ $count ->
         [one] { $count } file
        *[other] { $count } files
    }); { $missing ->
         [one] { $missing } recording
        *[other] { $missing } recordings
    } missing from the library and not in the file.
pnl-imported = Imported the playlist “{ $name }” ({ $count ->
         [one] { $count } file
        *[other] { $count } files
    }).
pnl-imported-missing = Imported the playlist “{ $name }” ({ $count ->
         [one] { $count } file
        *[other] { $count } files
    }); { $missing ->
         [one] { $missing } recording
        *[other] { $missing } recordings
    } missing – the changes were kept.
pnl-err-in-use = The recording is used in playlists: { $names }. Remove it from them first.
pnl-err-in-use-short = The recording is used in a playlist.
pnl-err-name = Enter a playlist name (up to 200 characters).
pnl-err-too-new = This playlist file comes from a newer version of TeacherPlay.
pnl-err-playlist = Playlist error: { $error }
pnl-err-export-too-large = The playlist was not exported: the file would be too large to import again. Remove some saved fragments or items and try again.
pnl-err-import-too-large = The playlist was not imported: the file is too large or has too many elements.
pnl-err-missing-file = The file "{ $name }" is missing from the library.

## Automatic split into parts
split-part-label = Part { $number }
split-title = Parts preview
split-gap = Gap between parts ≥
split-gap-tip = A pause at least this long separates exercise parts. Shorter pauses (between sentences) stay inside a part.
split-min-part = Min. part
split-min-part-tip = A shorter part (e.g. just the exercise title) is joined with its neighbour.
split-summary = Parts: { $parts } (new markers: { $added }, moved: { $moved }, removed: { $removed })
split-user-markers = Your markers ({ $count }) stay unchanged.
split-none = No parts found – the recording has no sound above the silence threshold.
split-up-to-date = The part markers are already up to date.
split-apply = Apply
split-apply-tip = Saves the "Part 1…N" markers as one step – a single Ctrl+Z undoes all of it.
split-cancel = Cancel
split-applied = Split into parts applied: { $parts }.
split-stale = The parts changed since the preview was shown (e.g. silence threshold) – check the preview and apply again.

## Settings and window layouts
set-open = Settings
set-open-tip = Program appearance (window layout, mode, theme), language and updates
set-title = Settings
set-appearance = Appearance
set-mode = Mode
set-theme = Theme
set-language = Language
mode-light = Light
mode-system = System
mode-dark = Dark
theme-ruby = Ruby
theme-sapphire = Sapphire
theme-emerald = Emerald
theme-amethyst = Amethyst
theme-citrine = Citrine
theme-onyx = Onyx
set-layout = Window layout
layout-classic = Classic
layout-classic-desc = Files and playlists at the top, below them the control bar, waveform and detail line.
layout-studio = Studio
layout-studio-desc = Files and playlists in a side panel with tabs, a tall waveform, controls at the bottom. For wide screens.
layout-lesson = Lesson
layout-lesson-desc = For teaching: a large waveform and buttons, lists hidden under "☰", no editing tools.
lesson-menu-tip = Show or hide files and playlists
pnl-err-history-refs = The recording was not removed: the undo history refers to it.

## Launcher (TeacherPlay.exe) – message box when the program cannot start
launcher-error-title = TeacherPlay
launcher-error-no-version = TeacherPlay cannot start: no installed version of the program was found. Please install TeacherPlay again. Your recordings, playlists and settings have not been changed.
launcher-error-start-failed = TeacherPlay (version { $version }) could not start ({ $detail }). Try again or install TeacherPlay again. Your recordings, playlists and settings have not been changed.
launcher-error-other = TeacherPlay cannot read its installation information. Try again or install TeacherPlay again. Your recordings, playlists and settings have not been changed.

## Updates (banner, going back to the previous version, Settings → Updates)
upd-updated = TeacherPlay has been updated to version { $version }.
upd-roll-back = Go back to the previous version
upd-roll-back-tip = Restarts version { $version }. Automatic updates will be turned off.
upd-dismiss = Hide
upd-available = A new version { $version } is available.
upd-available-failed = Version { $version } is available, but it did not start correctly before, so it will not be installed automatically.
upd-available-admin = A new version { $version } is available. An administrator has turned off automatic updates on this computer.
upd-install = Install
upd-downloading = Downloading update { $version }…
upd-verifying = Checking update { $version }…
upd-installing = Installing update { $version }…
upd-installed = Version { $version } is ready. It will be used after the program restarts.
upd-restart = Restart now
upd-restart-manual = Close TeacherPlay and start it again to finish.
upd-fallback = Version { $from } did not start correctly, so TeacherPlay went back to version { $to }.
upd-fallback-restored = Version { $from } did not start correctly, so TeacherPlay went back to version { $to } and restored your data from before the update. Changes made in version { $from } were kept in the copy “{ $folder }” (snapshots folder in the program data).
upd-restored = Your data from before the update has been restored. Changes made in the newer version were kept in the copy “{ $folder }” (snapshots folder in the program data).
upd-err-integrity = The update failed: the downloaded file is damaged. The program will try again next time it starts.
upd-err-signature = The update was rejected: the file's digital signature is not valid.
upd-err-disk = The update failed: not enough disk space or no permission to write.
upd-err-snapshot = The update was stopped: a copy of your data could not be saved. Your data has not been changed.
upd-err-internal = The update failed because of a program error.
upd-err-network = The update could not be downloaded. Check your internet connection and try again.
upd-err-busy = An update is already running in another TeacherPlay window.
upd-err-schema-too-new = The program data comes from a newer version of TeacherPlay and there is no copy of it for this version. Install the newer version. Your data has not been changed.
upd-err-db-in-use = Your data from before the update cannot be restored because another TeacherPlay window is using it. Close all program windows and start it again.
upd-err-state = The update settings could not be changed: { $error }
upd-err-changed = The installed program versions have changed in the meantime. Restart the program and try again.
upd-confirm-title = Go back to the previous version
upd-confirm-text = TeacherPlay will restart in version { $version } and automatic updates will be turned off (you can turn them on in Settings). If the newer version changed how data is stored, your data from before the update will come back, and changes made since then will be kept in a separate copy.
upd-confirm-ok = Go back and restart
upd-confirm-cancel = Cancel
set-updates = Updates
set-version = Program version: { $version }
set-updates-unmanaged = Updates only work in a program installed with the installer.
set-auto-update = Install updates automatically
set-auto-update-tip = Off: the program stays at this version (“pinned”) and a small message at the top of the window tells you about a new version.
set-auto-update-admin = This setting applies to all users of this computer and only an administrator can change it (run TeacherPlay as administrator).
set-roll-back = Go back to version { $version }…

# Phase 7: review 3 (P3-W4, P3-D3), controls in settings
err-files-skipped = { $count } files skipped – they are not audio files or cannot be read.
err-import-video = The playlist contains a video file instead of a recording – it was not imported.
err-import-not-audio = The playlist contains a recording that cannot be read – it was not imported.
pnl-queued = Another task is running – the files will be added when it finishes.
set-controls = Controls
set-jump = Skip ±5/10/30 s counted in
set-jump-schedule = playback time (after pause changes)
set-jump-original = original recording time
set-remote = Remote control keys
set-remote-hint = A presentation remote sends ordinary keys. Click “Add key” and press the button on the remote.
set-remote-add = Add key
set-remote-press = Press a key…
set-remote-clear = Clear
set-remote-none = none
set-remote-conflict = The key { $key } is already assigned to: { $action }. Assign it here?
set-remote-assign = Assign
set-remote-cancel = Cancel
set-remote-reset = Restore defaults

## On-demand update check (Settings → Updates)
upd-check-now = Check for updates now
upd-check-checking = Checking for updates…
upd-check-up-to-date = You have the latest version ({ $version }).
upd-check-ready = Version { $version } is available. It has been downloaded and will be used after you restart the program.
upd-check-paused = Version { $version } is available. Automatic updates are turned off, so it will not be installed.
upd-check-offline = No connection to GitHub. Check your internet connection and try again.
upd-check-error = Could not check for updates.

## About
about-title = About
about-name-version = { $name } { $version }
about-author = Author: { $author }
about-license = License: { $license }
about-license-text = Full license text
about-notices = Third-party library licenses
about-repository = Source code on GitHub

## Selection on the waveform, detail line with many parts, saved fragments (1.1)
wf-hint-select = Click: select · Ctrl+click: add or remove · Shift+click: select a range · Double-click: play only this part
wf-menu-add-detail = Add to detail line
wf-menu-play-selection = Play selection
wf-menu-clear-selection = Clear selection (Esc)
mk-hint-add = Double-click to add a marker
detail-title-empty = Detail line
detail-title-line = Detail line · parts: { $parts } · recordings: { $recordings } · { $length }
detail-empty-line = Select parts on the waveform and drag them here, or right-click and choose “Add to detail line”.
detail-hint-line = Click: set the Start marker · Drag: change the order · Right-click: menu
detail-clear = Clear
detail-clear-tip = Remove all parts from the detail line (Ctrl+Z brings them back)
detail-close-tip = Collapse the detail line
detail-show = Show
detail-show-tip = Show the detail line
detail-start = Start
detail-gap-invalid = Enter the gap in seconds, e.g. 0.6
detail-menu-remove-part = Remove from detail line (Delete)
detail-menu-clear-start = Remove the Start marker
detail-part-caption = { $name } · part { $number } · { $length }
detail-part-caption-short = { $name } · { $length }
detail-part-missing = { $name } · recording missing – skipped
detail-skipped = Skipped parts with no recording: { $count }
detail-part-unreadable = { $name } · cannot be opened – skipped
detail-skipped-unreadable = Skipped parts that cannot be played: { $count }. Could not open: { $names }.
pl-copy-missing-recordings = Copied the playlist; { $count ->
         [one] { $count } part is
        *[other] { $count } parts are
    } waiting for recordings that are not in the library.
pl-copy-files-not-added = Files not added to the playlist copy because they are no longer in the library: { $count }.
detail-nothing-to-play = The detail line has no parts to play.
detail-no-parts-selected = Select at least one part with sound on the waveform.
dl-title = Saved fragments
dl-save = Save
dl-save-tip = Save the current detail line as a new list
dl-empty = No saved fragments yet. Save the detail line with the floppy disk button.
dl-row-tip = { $name } – parts: { $count }. Double-click to load it into the detail line.
dl-menu-load = Load into detail line
dl-menu-play = Play
dl-menu-rename = Rename (F2)
dl-menu-replace = Replace with current detail line
dl-menu-remove = Delete list (Delete)
dl-dlg-rename-title = Rename list
dl-default-name = Fragments
act-clear-selection = Clear selection
act-delete-selected = Delete selected
act-rename = Rename
history-detail-add = parts added to detail line
history-detail-remove = part removed from detail line
history-detail-move = detail line reordered
history-detail-clear = detail line cleared
history-detail-gap = gap between parts changed
history-detail-start = Start marker changed
history-detail-list-save = fragments saved
history-detail-list-rename = fragment list renamed
history-detail-list-remove = fragment list deleted
history-detail-list-replace = fragment list replaced
history-detail-list-move = fragment list moved
history-detail-list-load = fragment list loaded
history-part-note-set = part description added
history-part-note-edit = part description changed
history-part-note-remove = part description removed

# 1.1 – round 2 after testing (panels, Settings, gaps, part descriptions)
pnl-more = More commands
pnl-dlg-saveas-hint = Enter a playlist name…
dl-open = Open
dl-open-tip = Load the selected list into the detail line (same as double-click)
detail-gap-tip = Gap after the part: click to type the length (Enter saves, Esc cancels); the mouse wheel or ↑/↓ arrows change it by 0.1 s (0–30 s)
wf-menu-describe = Describe part… (F2)
wf-note-hint = Part description (Enter saves, Esc cancels, empty removes)
set-remote-edit = Remote keys…
