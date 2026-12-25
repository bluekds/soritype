# soritype README demo

`demo.gif` shows Korean dictation with Right Ctrl (hold) and Right Ctrl + Win
(toggle). It loops every 14.4 seconds at 800×450 and 15 fps. `poster.png`
shows both pasted lines at 10.2 seconds, before GIF color reduction.

## Regenerate

Use Python 3.12 with Pillow 13, ffmpeg, Malgun Gothic regular and bold,
and the repository's `../tray_idle.png`. From this directory run

```powershell
python render.py
```

The script uses `C:\bin\ffmpeg.exe` or ffmpeg on PATH and the fonts in
`C:\Windows\Fonts`. Set `FFMPEG` or pass `--ffmpeg`, `--font` and
`--bold` to override paths. It creates and removes `_frames/` during
rendering and replaces both outputs. No screen recording or audio is used.

`demo-en.gif` and `poster-en.png` show English dictation for `README.en.md`.
The speaker updates the meeting time and offers to email the slides. The
speech bubble, pasted notes, status messages and controls are in English.
This version uses Segoe UI regular and bold from `C:\Windows\Fonts`.

```powershell
python render.py --lang en
```
