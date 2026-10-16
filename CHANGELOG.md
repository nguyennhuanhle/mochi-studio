# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/).

## [0.3.0] - 2026-10-16

The v2 feature set. Projects are saved with schema version 3; version 0.2 cannot open them, and 0.2 projects are upgraded automatically (a backup is kept). The installer is about 15 MB larger (bundled voice clean-up, voice activity and face detection models, music library) and now ships the `mochi-llm.exe` helper. Optional AI models are downloaded only after you agree and are checked with SHA-256.

### Changed
- Changing clip speed now keeps the voice pitch by default, including in older projects (it used to sound "chipmunk"-like at 2×). Turn "Keep pitch" off per clip for the old sound.

### Recording
- Draw on the screen while recording (pen, highlighter, arrow, box; Ctrl+Shift+D). Strokes are stored as data and can be recolored, retimed, hidden or deleted in the editor.
- Teleprompter window: auto-scroll, speed, font size, background, mirror mode; excluded from capture.
- Scheduled start, auto-stop after N minutes, and an opt-in pause when there is no mouse, keyboard or speech for N minutes.
- Record into the open project: the new recording is inserted at the playhead in one undo step.
- Replay buffer: keep the last 30 s – 5 min and save it as a new project with Ctrl+Shift+F10 or the Save button; turning it off deletes the buffered data.
- Opt-in step recording: a screenshot, the click position and the clicked element's name (UI Automation) for each click; password fields and text input are never read.
- Windows excluded from capture use `WS_EX_LAYERED` on Windows versions before 11 22H2, where the exclusion flag could otherwise be ignored.

### Screenshots
- Area / window / full-screen capture on a frozen screen (Ctrl+Shift+F8), scrolling capture, and an image annotator (arrows, shapes, callouts, text, blur, pixelate, numbered steps, crop) that saves to a new file and can copy to the clipboard or add the image to the open project.

### Editing
- Transcript panel: click a word to seek, select and delete words to cut on every unlocked track (captions and markers move with the cut); spelling fixes only change captions.
- Find filler words and silences; speed up typing and idle stretches. Everything is reviewed in a list and applied in one undo step.
- Find sensitive information with on-device OCR that reads Vietnamese (emails, phone numbers, API keys / tokens, card numbers, your keywords) and blur it with regions that follow scrolling text. Text read by OCR is never stored.
- Blur a moving object: box it once at the playhead and the blur follows it; a marker shows where tracking was lost.
- "Clean voice (strong)": deep-learning noise and reverb reduction (DPDFNet, bundled).
- Brand kit: logo watermark, three intro / outro templates, a CC0 music library with loop-to-fit, animated gradient backgrounds.
- Style track: change background, padding, corners or cursor style for part of a recording, with smooth transitions.
- Smart webcam: frame the face, hide while silent, move away from the cursor.
- Cursor tilt, return-to-start for loops, webcam size while zoomed, and "ignore single clicks" for auto-zoom.
- Speaker labels for captions (rename, show in captions and SRT / VTT).
- Title, chapter and summary suggestions from a local language model (Qwen3.5-2B, run in a separate process); only what was said, reviewed before applying.
- Step-by-step guide editor: auto-written step text, reorder, merge, delete, annotate images.
- Ctrl+K command palette for every editor action.
- "Delete in / out range on all tracks" (ripple across every unlocked track, captions and markers included).

### Export
- Chapters from markers: YouTube-ready list with warnings, and chapters written into MP4.
- Animated WebP (with transparency) and animated AVIF.
- Copy the exported file or the current frame to the clipboard.
- Step-by-step guides to HTML, Markdown, PDF (through Microsoft Edge) and Word (.docx).

### System
- One catalog for optional AI models with SHA-256 checks; models can be removed from the home screen.
- Heavy analysis runs in the background with progress and cancel, and waits while a recording (or the replay buffer) is running.

### Fixed
- The preview could appear on top of a dialog when it was opened and closed quickly.
- Audio-only Opus files were treated as 6.5 ms longer than they are, leaving a tiny gap where looped music joins.

## [0.2.0] - 2026-10-15

The full version (v1). Projects are saved with schema version 2; version 0.1 cannot open them, and 0.1 projects are upgraded automatically (a backup is kept).

### Recording
- Window recording follows the window when it moves.
- Option to capture only the recorded app's audio (WASAPI process loopback, Windows 10 2004 or later; falls back to system audio with a warning).
- Named recording presets; option to start without the background and frame.

### Editing
- Keyframes (position, scale, rotation, opacity) with easing; fade, slide and wipe transitions; typewriter text.
- Callouts, arrows, shapes, spotlight regions and a keystroke overlay.
- Cursor spotlight, magnifier, click sounds, cursor styles and motion blur.
- Webcam background blur / removal (local ONNX Runtime, CPU), chroma key, and camera-only, split and floating-card layouts.
- Brightness, contrast, saturation, borders and device frames.
- Noise reduction, loudness normalization (−16 LUFS), compression and ducking.
- Local Whisper subtitles with editing, styles, animated word highlighting and SRT / VTT import / export.
- Freeze frames, markers, clip groups, magnetic tracks, brand theme and effect presets; tracks can be deleted; effects can be applied to every clip of a recording.

### Export
- M4A / MP3 audio-only export and WebM with a transparent background.
- Burned-in subtitles or an `.srt` sidecar; batch export and one file per marker; save frame as PNG; pack / unpack a project as `.zip`.
- "Check for updates" shows the current version and opens the Releases page (the app makes no network requests on its own).

### Fixed
- Background, padding and corner changes now apply to every part of a split recording.
- Transcription pauses while a recording is in progress.

## [0.1.0] - 2026-10-14

First public preview for Windows 10 (1903+) and Windows 11.

### Recording
- Record the full screen, a window, or a custom area (drag, exact pixel size, or 16:9 / 9:16 / 1:1 / 4:3 presets).
- Separate tracks for screen, webcam, microphone and system audio, with a webcam preview and level meters.
- Native-resolution capture at 30 / 60 fps with three quality levels; hardware encoders with a software fallback.
- Rebindable global shortcuts with conflict suggestions, a countdown, pause / resume segments, and a floating control bar excluded from capture.
- Cursor highlight (color, size, strength), remembered between recordings.
- Opt-in keystroke capture (shortcuts only, or every key with a warning).
- Crash recovery, safe stop on a full disk, and continued recording when a webcam or microphone is unplugged (the lost range is marked on the timeline).

### Editing
- Auto-polish on stop: background, padding, rounded corners, shadow, automatic zoom, and a smoothed cursor with click ripples.
- Multi-track timeline with split, trim, ripple delete, snapping, track lock, volume and unlimited undo / redo.
- Editable zoom track, webcam picture-in-picture options, text, blur / pixelate, aspect ratios, speed, fades and audio separation.
- Import of common video, audio and image formats, including animated GIF; relinking of missing media; proxies for 4K media.
- Autosave every 60 seconds and 10 rolling backups, with a recovery prompt after a crash.

### Export
- MP4 (H.264, plus HEVC / AV1 when supported) and GIF, presets, and in / out range export.
- Export runs in a separate process with progress, cancellation and a per-project queue.

[0.3.0]: https://github.com/nguyennhuanhle/mochi-studio/releases/tag/v0.3.0
[0.2.0]: https://github.com/nguyennhuanhle/mochi-studio/releases/tag/v0.2.0
[0.1.0]: https://github.com/nguyennhuanhle/mochi-studio/releases/tag/v0.1.0
