"""Draw the soritype README demo. All times are in seconds."""
import argparse
from functools import lru_cache
from math import cos, sin
import os
from pathlib import Path
import shutil
import subprocess

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent
S = 3
SIZE = (800, 450)
FPS = 15
COUNT = 216
LEFT, RIGHT = 26, 402
CENTER = SIZE[0] // 2
# Recording starts, key action completes, bubble clears, sentence lands.
TIMES = ((22, 56, 61, 69), (93, 139, 144, 152))
BLUE, INK, GRAY = "#3D66EA", "#17253D", "#536481"
BG, WHITE, GREEN = "#F4F6FA", "#FFFFFF", "#4CC38A"
WORDS = ("내일 회의는 3시로 옮길게요", "자료는 메일로 보내 드릴게요")
EN_WORDS = ("The meeting is now at 3 PM", "I will email you the slides")
FONT = (r"C:\Windows\Fonts\malgun.ttf", r"C:\Windows\Fonts\malgunbd.ttf")


EN = False
SEGOE = (r"C:\Windows\Fonts\segoeui.ttf", r"C:\Windows\Fonts\segoeuib.ttf")


def ease(t, start, end):
    u = min(1, max(0, (t-start)/(end-start)))
    return u*u*(3-2*u)


def px(*values):
    return tuple(round(x*S) for x in values)


@lru_cache(None)
def font(size, bold, latin=False):
    return ImageFont.truetype((SEGOE if latin else FONT)[bold], size*S)


class Layer:
    def __init__(self, bg=None):
        self.im = Image.new("RGBA", px(*SIZE), bg)
        self.d = ImageDraw.Draw(self.im)

    def box(self, rect, radius, fill, edge=None, width=1):
        self.d.rounded_rectangle(px(*rect), round(radius*S), fill, edge, round(width*S))

    def label(self, x, y, text, size, color=INK, bold=False, center=False):
        f = font(size, bold, EN)
        w = f.getlength(text)/S
        # Use a common baseline even when the digits or words change.
        self.d.text(px(x-w/2 if center else x, y+size*.36), text, color, f, anchor="ls")
        return w

    def add(self, other, opacity=1, dy=0):
        if opacity <= 0:
            return
        src = other.im
        if opacity < 1:
            src = src.copy()
            src.putalpha(src.getchannel("A").point(lambda a: round(a*opacity)))
        self.im.alpha_composite(src, px(0, dy))

    def finish(self):
        im = self.im.convert("RGB").resize(SIZE, Image.Resampling.LANCZOS)
        # Keep even the resampled shadow and antialiasing inside the margin.
        ImageDraw.Draw(im).rectangle((0, 0, SIZE[0]-1, SIZE[1]-1), outline=BG, width=24)
        return im


@lru_cache(None)
def editor():
    a = Layer(BG)
    left, right = LEFT, RIGHT
    shade = Layer()
    shade.box((left+9, 76, right-1, 288), 19, (35, 61, 113, 30))
    shade.im = shade.im.filter(ImageFilter.GaussianBlur(4*S))
    a.add(shade)
    a.box((left, 67, right, 280), 18, WHITE, "#DFE5F0")
    a.box((left+1, 113, right-1, 114), 0, "#E9EDF5")
    a.box((left+24, 81, left+39, 99), 3, "#EEF3FF", BLUE, 1.6)
    for y, w in [(87, 7), (92, 5)]:
        a.box((left+28, y, left+28+w, y+1.5), .75, BLUE)
    a.label(left+49, 90, ("Notes" if EN else "메모"), 16, GRAY, True)
    for x in (right-48, right-39, right-30):
        a.box((x-2, 88, x+2, 92), 2, "#93A1B9")
    a.label(left+30, 145, ("Meeting notes" if EN else "회의 메모"), 23, INK, True)
    return a.im


def controls(t, mode):
    a = Layer()
    title = (("Hold to talk: Right Ctrl", "Toggle on and off: Right Ctrl + Win") if EN else ("길게 누르고 말하기: 오른쪽 Ctrl", "한 번 눌러 켜고 끄기: 오른쪽 Ctrl + Win"))[mode]
    x = CENTER - (font(20, True, EN).getlength(title)/S+38)/2
    a.box((x, 27, x+26, 53), 13, BLUE)
    a.label(x+13, 39.5, str(mode+1), 16, WHITE, True, True)
    a.label(x+38, 40, title, 20, INK, True)
    stop = TIMES[mode][1]/FPS
    intervals = [(6.04, 6.36), (stop-.12, stop+.19)] if mode else [(1.2, stop-.14)]
    down = sum(ease(t, p, p+.12)-ease(t, q, q+.14) for p, q in intervals)
    y = 301 + down*4

    def cap(x, w, ctrl):
        a.box((x, 305, x+w, 355), 10, "#C0CDE3")
        for pressed, opacity in [(False, 1), (True, down)]:
            if not opacity:
                continue
            face = Layer() if pressed else a
            face.box((x, y, x+w, y+50), 10, BLUE if pressed else WHITE,
                     BLUE if pressed else "#BAC8DE")
            if ctrl:
                face.label(x+36, y+25, ("Right" if EN else "오른쪽"), 16, WHITE if pressed else GRAY, True, True)
            face.label(x+w-33, y+24, "Ctrl" if ctrl else "Win", 19,
                       WHITE if pressed else INK, True, True)
            if pressed:
                a.add(face, opacity)

    cap(CENTER-(113 if mode else 62), 124, True)
    if mode:
        a.label(CENTER+29, 326, "+", 22, "#6B7280", True, True)
        cap(CENTER+47, 66, False)
    return a


def speech(elapsed, mode):
    a = Layer()
    edge = "#D5DAE3"
    a.box((432, 129, 768, 181), 19, WHITE, edge)
    a.d.polygon(px(680, 179, 703, 193, 701, 179), WHITE)
    a.d.line(px(680, 180.5, 703, 193, 701, 180.5), edge, S)
    a.d.ellipse(px(681, 199, 735, 253), "#8A94A6")
    a.d.ellipse(px(700, 210, 716, 226), WHITE)
    a.box((693, 229, 723, 241), 6, WHITE)
    # Reveal whole words at full contrast, keeping the opening quote stationary.
    starts = (.2, .52, .92, 1.41, 1.78, 2.36) if mode else (.2, .47, .86, 1.08, 1.35, 1.62, 1.86)
    if not EN:
        starts = (.2, .92, 1.84, 2.36) if mode else (.2, .63, 1.27, 1.83)
    phrase = " ".join(w for w, start in zip(WORDS[mode].split(), starts) if elapsed >= start)
    if phrase:
        x = 600-font(19, True, EN).getlength(f"“{WORDS[mode]}”")/(2*S)
        a.label(x, 155, f"“{phrase}”", 19, "#1F2937", True)
    return a


def status(a, i, mode):
    start, stop, transcribe, paste = TIMES[mode]
    opacity = ease(i, start, start+2)-ease(i, paste+10, paste+14)
    if opacity <= 0:
        return
    dt = (min(i, stop)-start)/FPS
    listening = i < transcribe
    if listening:
        a.add(speech(dt, mode), ease(i, start, start+2)-ease(i, stop, transcribe))

    size = 17
    def width(text):
        return font(size, False, EN).getlength(text)/S

    if EN:
        busy, done = "Transcribing…", "Text inserted"
        msg = f"Listening  {dt:4.1f}s"
        hint = "  · Press Right Ctrl + Win to stop" if mode else ""
    else:
        busy, done = "받아쓰는 중…", "입력했습니다"
        msg = f"듣는 중  {dt:.1f}s"
        hint = "  · 오른쪽 Ctrl + Win 다시 누르면 끝" if mode else ""
    # Retract the meter and shortcut as the speech fades. Keep the timer
    # readable until the compact pill is ready for the transcription label.
    shrink = ease(i, stop, transcribe)
    full = width(msg+hint)+16+76
    content = full+(width(busy)-full)*shrink
    if not listening:
        content += (width(done)-width(busy))*ease(i, paste-1, paste+1)
        msg = busy if i <= paste else done
    dot = "#E5484D" if listening else "#F5A524" if i <= paste else GREEN
    pill = Layer()
    x = CENTER-(25+content)/2
    pill.box((x-18, 377, 2*CENTER-x+18, 423), 23, (31, 31, 31, 235))
    pill.box((x, 393, x+14, 407), 7, dot)
    pill.label(x+25, 400, msg, size, "#F2F2F2")
    if listening:
        level = .13+.75*(.5+.5*sin(11*dt+sin(5*dt)))*(.76+.24*cos(24*dt))
        left = x+25+width(msg)
        meter = min(76, x+25+content-left-16)
        if hint and i < stop+2:
            # The hint fades at its original size as the track retracts.
            extra = Layer()
            extra.label(left, 400, hint, size, "#F2F2F2")
            pill.add(extra, 1-ease(i, stop, stop+2))
            meter = content-width(msg+hint)-16
        if meter >= 5:
            l = x+25+content-meter
            pill.box((l, 398, l+meter, 402), 2, "#4A4A4A")
            pill.box((l, 398, l+max(4, meter*level), 402), 2, GREEN)
    a.add(pill, opacity)


@lru_cache(None)
def end_card():
    a = Layer(BG)
    with Image.open(ROOT.parent/"tray_idle.png") as icon:
        a.im.alpha_composite(icon.convert("RGBA").resize(px(64, 64), Image.Resampling.LANCZOS), px(368, 96))
    a.label(400, 195, ("SoriType" if EN else "soritype"), 45, INK, True, True)
    a.label(400, 263, ("Speak, and the text appears at your cursor." if EN else "말하면, 커서 자리에 글이 들어갑니다."), 24, INK, True, True)
    line = ("Offline, on your PC" if EN else "인터넷 없이, 내 PC 안에서")
    x = 400-(font(18, True, EN).getlength(line)/S+26)/2
    a.d.arc(px(x+3, 302, x+13, 315), 180, 360, BLUE, 2*S)
    a.box((x, 309, x+16, 321), 3, BLUE)
    a.box((x+7, 313, x+9, 317), 1, WHITE)
    a.label(x+26, 311, line, 18, BLUE, True)
    return a.finish()


BLANK = Image.new("RGB", SIZE, BG)


def frame(i):
    if i > 212:
        return Image.blend(BLANK, frame(0), ease(i, 212, COUNT-1))
    t = i/FPS
    # Each scene fades to the background before the next scene appears.
    if 171 <= i <= 212:
        end = ease(i, 171, 175)-ease(i, 208, 212)
        return Image.blend(BLANK, end_card(), end)
    opacity = 1-ease(i, 167, 171)
    a = Layer()
    a.im = editor().copy()
    a.d = ImageDraw.Draw(a.im)
    switch = ease(t, 5.46, 5.66)
    if switch < 1:
        a.add(controls(t, 0), 1-switch)
    enter = ease(t, 5.66, 5.87)
    if enter:
        a.add(controls(t, 1), enter)
    x, y = LEFT+30, 185
    first, second = TIMES[0][-1], TIMES[1][-1]
    if i >= first:
        x += a.label(x, y, WORDS[0]+".", 21)
    if t >= 5.66:
        x, y = LEFT+30, 222
    if i >= second:
        x += a.label(x, y, WORDS[1]+".", 21)
    mode = int(t >= 5.66)
    start, _, _, paste = TIMES[mode]
    idle_since = paste/FPS if i >= paste else 5.66 if mode else 0
    phase = (t-idle_since) % 1
    blink = 1 if start <= i <= paste else 1-ease(phase, .46, .59)+ease(phase, .86, .99)
    if blink:
        caret = Layer()
        caret.box((x+1, y-12, x+3, y+14), 1, BLUE)
        a.add(caret, blink)
    status(a, i, mode)
    scene = a.finish()
    return Image.blend(BLANK, scene, opacity) if opacity < 1 else scene


def main():
    global FONT, EN, WORDS
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ffmpeg", default=os.getenv("FFMPEG") or
                        (r"C:\bin\ffmpeg.exe" if Path(r"C:\bin\ffmpeg.exe").exists() else "ffmpeg"))
    parser.add_argument("--font", default=FONT[0])
    parser.add_argument("--bold", default=FONT[1])
    parser.add_argument("--lang", choices=("ko", "en"), default="ko")
    args = parser.parse_args()
    EN = args.lang == "en"
    if EN:
        WORDS = EN_WORDS
    suffix = "-en" if EN else ""
    FONT = (args.font, args.bold)
    folder = ROOT/"_frames"
    folder.mkdir()
    try:
        for i in range(COUNT):
            im = frame(i)
            im.save(folder/f"{i:03}.png", compress_level=1)
            if i == 153:
                im.save(ROOT/f"poster{suffix}.png")
        base = [args.ffmpeg, "-v", "error", "-y", "-framerate", str(FPS), "-i", str(folder/"%03d.png")]
        palette = str(folder/"palette.png")
        subprocess.run(base+["-vf", "palettegen=stats_mode=full", "-frames:v", "1", palette], check=True)
        subprocess.run(base+["-i", palette, "-lavfi", "paletteuse=dither=none:diff_mode=rectangle",
                             "-loop", "0", str(ROOT/f"demo{suffix}.gif")], check=True)
    finally:
        shutil.rmtree(folder)


if __name__ == "__main__":
    main()

