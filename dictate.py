"""Push-to-talk dictation for Windows: hold the right Ctrl key, speak, release -> the text is typed at the cursor.
(The hotkey can be changed from the tray menu: presets, or "pick" = press the key you want; kept in settings.json.)

    python dictate.py                  # tray icon + small "listening" overlay; auto device (CUDA GPU, else CPU)
    python dictate.py --device cpu     # never use the GPU
    python dictate.py --type           # type the text as key events instead of pasting (clipboard untouched)
    python dictate.py --list-devices   # microphones;  --mic N  to pick one

A short tap of right Ctrl (under --hold seconds), or right Ctrl used together with another key (Ctrl+C, Shift+Ctrl..)
does nothing special: the key always reaches Windows unchanged. Only a lone hold starts dictation.
After release: Silero VAD trims silence (nothing is typed if no speech was heard), the model transcribes,
textclean removes drawn-out fillers and stutters and applies replacements.txt, then the text goes to the window and
field that had the focus when the key was released:
  * pasted with Ctrl+V, and the previous clipboard is put back (kept out of Win+V history) — only when everything on
    the clipboard can be restored faithfully; otherwise (Office objects ...) it is typed as key events instead;
  * if the focus moved meanwhile, or the target refuses input (an administrator window), nothing is typed: the text is
    left on the clipboard and the overlay says so.
Audio and text stay on this PC. Nothing is written anywhere unless --log FILE (text) or --verbose (console) is given.
"""
import argparse
import collections
import json
import os
import queue
import sys
import threading
import time
from dataclasses import dataclass
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))


def _use_venv():
    """Started from a shortcut / autostart (no PYTHONPATH from run_dictate.cmd): use the packages that setup.cmd
    put in .venv next to this file (or up to two folders above, for the development layout)."""
    if os.environ.get("PYTHONPATH"):
        return
    import site
    for d in [HERE, *list(HERE.parents)[:2]]:
        sp = d / ".venv" / "Lib" / "site-packages"
        if sp.is_dir():
            site.addsitedir(str(sp))
            return


_use_venv()
import numpy as np  # noqa: E402

from asr_engine import ASR, SR, open_default  # noqa: E402
from textclean import Cleaner  # noqa: E402
from vad import FRAME, SileroVAD, regions_from_probs, speech_regions  # noqa: E402
import win_input as wi  # noqa: E402

__version__ = "1.2.0"  # installer/build.ps1 reads this: bump it here for every release
MAX_SECONDS = 120.0
TICK = 0.1
CAPTURE_SECONDS = 10.0
# GPU mode: give back the RAM that the CUDA libraries only needed at start-up / for new input lengths, after this
# long without dictation (~1 GB -> ~0.1 GB). A short warm-up right after brings back what inference uses.
IDLE_TRIM_SECONDS = 60.0
# GPU mode: while the mic is open, give the GPU a few ms of work this often so it does not drop to its idle clocks
# (10 s of speech: release-to-text 296 -> 122 ms on an RTX 4090, +33 W while recording). Not on battery.
KEEP_WARM_EVERY = 0.01
# Right Ctrl. Some Korean keyboard layouts deliver that key as the Hanja key: accept both by default.
DEFAULT_KEYS = (wi.VK_RCONTROL, wi.VK_HANJA)
# Right Alt likewise arrives as 한/영 on those layouts. 한/영 switches the input language the moment it goes down:
# when it is held for dictation, the switch is undone (a short tap still just switches, as usual).
PRESETS = [(DEFAULT_KEYS, "오른쪽 Ctrl (한자 키로 잡히는 경우 포함)"),
           ((0xA5, wi.VK_HANGUL), "오른쪽 Alt (한/영 키로 잡히는 경우 포함)"), ((0xA1,), "오른쪽 Shift"),
           ((0x91,), "Scroll Lock"), ((0x13,), "Pause")]


# Toggle mode: press this chord once to start listening, once more to stop (Esc cancels). Each group is one key
# that may arrive under several codes; the chord fires when a key of the last group goes down while every other
# group has a key held. Default: right Ctrl + Win (either Win key). () = off.
WIN_KEYS = frozenset((0x5B, 0x5C))
DEFAULT_CHORD = (frozenset(DEFAULT_KEYS), WIN_KEYS)
KEY_ALIASES = [frozenset(DEFAULT_KEYS), frozenset((0xA5, wi.VK_HANGUL)), WIN_KEYS]
GROUP_NAMES = {frozenset(DEFAULT_KEYS): "오른쪽 Ctrl", frozenset((0xA5, wi.VK_HANGUL)): "오른쪽 Alt", WIN_KEYS: "Win"}


def keys_name(keys):
    for k, name in PRESETS:
        if set(k) == set(keys):
            return name.split(" (")[0]
    return " / ".join(wi.key_name(k) for k in keys)


def key_group(vk):
    return next((g for g in KEY_ALIASES if vk in g), frozenset([vk]))


def chord_name(chord):
    if not chord:
        return "끔"
    return " + ".join(GROUP_NAMES.get(g) or " / ".join(wi.key_name(k) for k in sorted(g)) for g in chord)


def resample(x, rate):
    """To 16 kHz with a windowed-sinc low-pass first (no aliasing from 48 kHz mics)."""
    if rate == SR or not len(x):
        return x.astype(np.float32)
    fc = 0.45 * SR / rate  # cutoff just under 8 kHz, as a fraction of the input rate
    n = np.arange(-48, 49)
    h = 2 * fc * np.sinc(2 * fc * n) * np.hamming(len(n))
    y = np.convolve(x, h / h.sum(), mode="same")
    if rate % SR == 0:
        return y[::rate // SR].astype(np.float32)
    return np.interp(np.arange(0, len(y), rate / SR), np.arange(len(y)), y).astype(np.float32)


class Mic:
    """Opened on key-down (~40 ms to the first samples), closed on release."""

    def __init__(self, device=None):
        import sounddevice as sd

        self.sd, self.device = sd, device
        self.rate = self._probe()
        self.stream, self.chunks, self.level = None, [], 0.0

    def _probe(self):
        try:
            self.sd.check_input_settings(device=self.device, samplerate=SR, channels=1, dtype="float32")
            return SR
        except Exception:
            return int(self.sd.query_devices(self.device, "input")["default_samplerate"])

    def _cb(self, data, frames, t, status):
        x = data[:, 0].copy()
        self.chunks.append(x)
        self.level = float(np.sqrt(np.mean(x * x)))

    def _open(self):
        s = self.sd.InputStream(samplerate=self.rate, channels=1, dtype="float32", device=self.device,
                                callback=self._cb)
        s.start()
        return s

    def start(self):
        self.chunks, self.level, self.taken = [], 0.0, 0
        try:
            self.stream = self._open()
        except Exception:  # default mic changed (USB / Bluetooth headset) -> its rate may differ
            self.rate = self._probe()
            self.stream = self._open()

    def stop(self):
        s, self.stream = self.stream, None
        if s is not None:
            try:
                s.stop()
            finally:
                s.close()
        chunks, self.chunks = self.chunks, []
        x = np.concatenate(chunks) if chunks else np.zeros(0, np.float32)
        return resample(x, self.rate)

    def seconds(self):
        return sum(len(c) for c in self.chunks) / self.rate

    def take_new(self):
        """Samples recorded since the last call (as recorded: 16 kHz only when self.rate == SR)."""
        n = len(self.chunks)
        new, self.taken = self.chunks[self.taken:n], n
        return np.concatenate(new) if new else np.zeros(0, np.float32)


@dataclass
class Job:
    audio: np.ndarray
    t_release: float
    target: tuple
    typing: bool
    clean: bool
    space: bool
    probs: list = None  # VAD speech probability per frame, computed while recording (None: compute from audio)


class App:
    """State machine on its own thread (key events are only queued by the hook); ASR + output on another."""

    def __init__(self, asr, mic, cleaner, keys=DEFAULT_KEYS, hold=0.3, typing=False, clean=True, space=True,
                 log=None, verbose=False, ui=None, restore_after=0.45, on_change=None, chord=DEFAULT_CHORD,
                 trim_idle=False, keep_warm=False):
        self.asr, self.mic, self.cleaner, self.hold = asr, mic, cleaner, hold
        self.keys = frozenset(keys)
        self.chord = tuple(frozenset(g) for g in chord)  # toggle mode; () = off
        self.down = {}  # vk -> time it went down (to tell a fresh press from auto-repeat)
        self.capture_for, self.cap = "hold", []
        self.on_change = on_change or (lambda: None)  # settings changed (hotkey picked): save them
        self.typing, self.clean, self.space, self.log, self.verbose = typing, clean, space, log, verbose
        self.restore_after = restore_after
        self.ui = ui or (lambda *a: None)  # ui(state, info): overlay + tray, any thread
        self.events, self.jobs = queue.Queue(), queue.Queue()
        self.vad = SileroVAD()  # ASR thread
        self.svad = SileroVAD()  # control thread: runs on the audio while it is being recorded
        self.vprobs, self.vbuf = [], np.zeros(0, np.float32)
        self.trim_idle, self.trim_due, self.last_active = trim_idle, False, 0.0
        self.keep_warm, self.listening = keep_warm, threading.Event()  # ASR thread keeps the GPU busy while set
        self.state, self.t_down, self.next_tick, self.capture_until = "idle", 0.0, 0.0, 0.0
        self.down_vk = None  # which of the hotkeys is held
        self.tap = wi.tap_key  # replaceable in tests
        self.results = collections.deque(maxlen=50)  # (text, timings), for tests and the console
        self.key_down = wi.key_down  # replaceable in tests (no physical key there)
        threading.Thread(target=self._control, daemon=True, name="control").start()
        threading.Thread(target=self._work, daemon=True, name="asr").start()

    # hook thread: queue only
    def on_key(self, kind, vk, t=None):
        self.events.put((kind, vk, t or time.perf_counter()))

    def capture_key(self, what="hold"):  # any thread: the next key(s) pressed become the hold key / toggle chord
        self.events.put(("capture", what, time.perf_counter()))

    def set_keys(self, keys):  # any thread
        self.events.put(("setkeys", tuple(keys), time.perf_counter()))

    def set_chord(self, chord):  # any thread; () turns toggle mode off
        self.events.put(("setchord", tuple(tuple(g) for g in chord), time.perf_counter()))

    def chord_keys(self):
        return frozenset().union(*self.chord) if self.chord else frozenset()

    # ------------------------------------------------------------ control thread
    def _deadline(self):
        if self.state == "pending":
            return self.t_down + self.hold
        if self.state in ("recording", "toggled"):
            return self.next_tick
        if self.state == "capture":
            return self.capture_until
        if self.state in ("combo", "maxed"):
            return time.perf_counter() + 0.25  # watch for a release the hook did not see
        if self.state == "idle" and self.trim_due:
            return self.last_active + IDLE_TRIM_SECONDS
        return None

    def _control(self):
        while True:
            d = self._deadline()
            try:
                ev = self.events.get(timeout=None if d is None else max(0.0, d - time.perf_counter()))
            except queue.Empty:
                ev = None
            try:
                if ev:
                    self._on_event(*ev)
                self._tick(time.perf_counter())  # every iteration: key auto-repeat cannot starve the timers
            except Exception as e:  # keep the hotkey alive whatever happens (mic unplugged, ...)
                self._stop_mic()
                self.state = "combo"  # idle again once the key is up
                self.ui("error", str(e))

    def _start_mic(self):
        self.mic.start()
        self.svad.reset()
        self.vprobs, self.vbuf = [], np.zeros(0, np.float32)
        if self.keep_warm and wi.on_ac_power():
            self.listening.set()
            self.jobs.put("listen")  # wake the ASR thread from its blocking wait

    def _streaming(self):
        return getattr(self.mic, "rate", None) == SR and hasattr(self.mic, "take_new")

    def _feed_vad(self):
        """While recording: run the VAD on the audio so far, so almost nothing is left for after the release
        (15 s of speech: ~33 ms less from release to text)."""
        if self.vprobs is None or not self._streaming():
            return
        try:
            x = np.concatenate([self.vbuf, self.mic.take_new()])
            n = len(x) // FRAME * FRAME
            for i in range(0, n, FRAME):
                self.vprobs.append(self.svad(x[i:i + FRAME]))
            self.vbuf = x[n:]
        except Exception:  # never let the VAD stop the hotkey: the ASR thread runs it on the whole audio instead
            self.vprobs = None

    def _vad_rest(self, audio):
        """Probabilities for the whole recording: the frames done while recording + the rest of `audio` (the same
        frames speech_regions would use), or None when the VAD could not run while recording."""
        probs, self.vprobs, self.vbuf = self.vprobs, [], np.zeros(0, np.float32)
        if probs is None or not self._streaming():
            return None
        try:
            for i in range(len(probs) * FRAME, len(audio) - FRAME + 1, FRAME):
                probs.append(self.svad(audio[i:i + FRAME]))
        except Exception:
            return None
        return probs

    def _stop_mic(self):
        self.listening.clear()
        try:
            return self.mic.stop()
        except Exception:
            return np.zeros(0, np.float32)

    def _released_unseen(self):
        """The key is up but no key-up event is waiting: the hook missed it (lock screen, UAC, admin window).
        Order matters: the hook queues the event before Windows updates the async key state."""
        return not any(self.key_down(k) for k in self.keys) and self.events.empty()

    def _cancel(self):
        self._stop_mic()
        if self.state in ("recording", "toggled"):
            self.ui("cancel", None)

    def _chord_hit(self, vk, fresh):
        """vk just went down (not auto-repeat) and completes the toggle chord. The other keys come from our own
        record of key events, in event order: the async key state can already show a key whose event is still
        queued, which would let one press both start and stop."""
        if not (fresh and self.chord) or vk not in self.chord_keys():
            return False
        return all(any(k in self.down for k in g) for g in self.chord)

    def _mask_chord(self):
        """Releasing Win / Alt of the chord must not open the Start menu / menu bar; 한/영 must not switch."""
        try:
            held = [k for k in self.chord_keys() if k in self.down]
            if any(k in wi.MENU_KEYS for k in held):
                self.tap(0xE8)
            if wi.VK_HANGUL in held:
                self.tap(wi.VK_HANGUL)
        except wi.InputBlocked:
            pass

    def _on_capture(self, kind, vk, fresh):
        if kind == "down" and not fresh:
            return  # auto-repeat
        if kind == "down" and vk == 0x1B and not self.cap:  # Esc
            self.state = "idle"
            self.ui("capturecancel", None)
            return
        if self.capture_for == "hold":
            if kind != "down":
                return
            if not wi.hotkey_ok(vk):
                self.ui("capturebad", wi.key_name(vk))
            elif len(self.chord) == 1 and vk in self.chord[0]:
                self.ui("capturesame", wi.key_name(vk))
            else:
                self.keys = frozenset([vk])
                self.state = "combo"  # it is held right now: idle once released
                self.ui("keyset", keys_name(self.keys))
                self.on_change()
            return
        # toggle chord: collect up to 2 keys, decide on the first release
        if kind == "down":
            if not wi.hotkey_ok(vk):
                self.ui("capturebad", wi.key_name(vk))
                return
            if vk in wi.MENU_KEYS:
                try:
                    self.tap(0xE8)  # no Start menu / menu bar when it is let go
                except wi.InputBlocked:
                    pass
            if len(self.cap) < 2 and vk not in self.cap:
                self.cap.append(vk)
            return
        if vk not in self.cap:
            return
        chord = tuple(dict.fromkeys(key_group(k) for k in self.cap))
        self.cap = []
        if len(chord) == 1 and chord[0] & self.keys:
            self.ui("capturesame", chord_name(chord))  # still capturing: try another
            return
        self.chord = chord
        self.state = "combo"  # some of it may still be held: idle once released
        self.ui("chordset", chord_name(self.chord))
        self.on_change()

    def _submit(self, now):
        target = wi.focus_target()  # before anything slow: the place the user was typing when they let go
        self.ui("busy", None)  # before the job exists, so its result can never arrive first
        audio = self._stop_mic()
        self.jobs.put(Job(audio, now, target, self.typing, self.clean, self.space, self._vad_rest(audio)))
        self.trim_due, self.last_active = self.trim_idle, now

    def _on_event(self, kind, vk, t):
        st = self.state
        if kind in ("capture", "setkeys", "setchord"):
            if st in ("pending", "recording", "toggled"):
                self._cancel()
            if kind == "setkeys":
                self.keys = frozenset(vk)
                self.state = "idle"
                self.ui("keyset", keys_name(self.keys))
                self.on_change()
            elif kind == "setchord":
                self.chord = tuple(frozenset(g) for g in vk)
                self.state = "idle"
                self.ui("chordset", chord_name(self.chord))
                self.on_change()
            else:
                self.capture_for, self.cap = vk or "hold", []
                self.state, self.capture_until = "capture", t + CAPTURE_SECONDS
                self.ui("capture", self.capture_for)
            return
        fresh = kind == "down" and vk not in self.down
        if kind == "down":
            self.down.setdefault(vk, t)
        else:
            self.down.pop(vk, None)
        if st == "capture":
            self._on_capture(kind, vk, fresh)
            return
        if st == "toggled":  # listening hands-free: only the chord (stop) and Esc (cancel) matter
            if self._chord_hit(vk, fresh):
                self._mask_chord()
                self._submit(t)
                self.state = "combo"  # idle once the keys are up
            elif fresh and vk == 0x1B:
                self._cancel()
                self.state = "idle"
            return
        if st in ("idle", "pending", "recording") and self._chord_hit(vk, fresh) and \
                not wi.modifiers_down(exclude=self.chord_keys() | self.keys):
            if st == "idle":
                self._start_mic()
            self._mask_chord()
            self.state, self.next_tick = "toggled", t  # (from pending/recording: keep what the mic already has)
            return
        if vk in self.keys:
            if kind == "down":
                if st == "idle":
                    if wi.modifiers_down(exclude=self.keys):  # Shift/Alt/Win/left Ctrl already held: a shortcut
                        self.state = "combo"
                    else:
                        self.state, self.t_down, self.down_vk = "pending", t, vk
                        self._start_mic()
                return  # auto-repeat while held
            if st == "recording" or (st == "pending" and t - self.t_down >= self.hold):
                self._submit(t)
            elif st == "pending":
                self._cancel()
            self.state = "idle"
            return
        if kind == "down" and st in ("pending", "recording"):  # another key while holding: Ctrl+X shortcut
            self._cancel()
            self.state = "combo"

    def _tick(self, now):
        st = self.state
        if st in ("pending", "recording", "toggled"):
            self._feed_vad()
        elif st == "idle" and self.trim_due and now >= self.last_active + IDLE_TRIM_SECONDS:
            self.trim_due = False
            wi.trim_memory()
            self.jobs.put(None)  # warm-up on the ASR thread: brings back the pages inference needs
        if self.down and self.events.empty():  # forget keys whose release the hook missed (not just-pressed ones)
            for k in [k for k, t0 in self.down.items() if now - t0 > 0.5 and not self.key_down(k)]:
                del self.down[k]
        if st == "toggled" and now >= self.next_tick:
            self.next_tick = now + TICK
            if self.mic.seconds() >= MAX_SECONDS:
                self._submit(now)
                self.state = "idle"
            else:
                self.ui("listen", (self.mic.seconds(), self.mic.level, chord_name(self.chord)))
            return
        if st == "capture" and now >= self.capture_until:
            self.state = "idle"
            self.ui("capturecancel", None)
            return
        if st == "pending" and now >= self.t_down + self.hold:
            if self._released_unseen():
                self._cancel()
                self.state = "idle"
            else:
                self.state, self.next_tick = "recording", now
                st = "recording"
                try:
                    if self.down_vk in wi.MENU_KEYS:  # Alt / Win: their release must not open a menu
                        self.tap(0xE8)
                    elif self.down_vk == wi.VK_HANGUL:  # it switched the input language on the way down: undo
                        self.tap(wi.VK_HANGUL)
                except wi.InputBlocked:
                    pass
        if st == "recording" and now >= self.next_tick:
            self.next_tick = now + TICK
            if self._released_unseen():
                self._cancel()  # we never saw the release: do not type audio nobody confirmed
                self.state = "idle"
            elif self.mic.seconds() >= MAX_SECONDS:
                self._submit(now)
                self.state = "maxed"  # ignore the rest of this hold
            else:
                self.ui("listen", (self.mic.seconds(), self.mic.level))
        elif st in ("combo", "maxed") and self._released_unseen():
            self.state = "idle"

    # ------------------------------------------------------------ ASR thread
    def _work(self):
        while True:
            if self.listening.is_set():
                try:
                    job = self.jobs.get_nowait()
                except queue.Empty:
                    try:
                        self.asr.keep_warm()
                    except Exception:
                        self.listening.clear()
                    time.sleep(KEEP_WARM_EVERY)  # (a queue timeout would wait 15 ms on Windows; sleep is exact)
                    continue
            else:
                job = self.jobs.get()
            if isinstance(job, str):  # "listen": just wakes this loop
                continue
            try:
                if job is None:
                    self.asr.transcribe(np.zeros(SR, np.float32))
                    continue
                self._finish(job)
            except Exception as e:
                self.ui("jobfail", str(e))

    def _finish(self, job):
        audio = job.audio
        dur = len(audio) / SR
        if dur < 0.2:
            regions = []
        elif job.probs is not None:
            regions = regions_from_probs(job.probs, dur, min_speech=0.15, pad=0.25)
        else:
            regions = speech_regions(audio, self.vad, min_speech=0.15, pad=0.25)
        if not regions:
            self.ui("nospeech", None)
            self.results.append(("", {"audio_s": round(dur, 2)}))
            return
        a, b = int(regions[0][0] * SR), int(regions[-1][1] * SR)
        t0 = time.perf_counter()
        raw = self.asr.transcribe(audio[a:b])
        t1 = time.perf_counter()
        text = self.cleaner(raw, fillers=job.clean) if self.cleaner else raw
        if not text:
            self.ui("nospeech", None)
            self.results.append(("", {"audio_s": round(dur, 2)}))
            return
        self._t_sent = None
        how = self._output(text + (" " if job.space else ""), job)
        t2 = self._t_sent or time.perf_counter()  # Ctrl+V sent (the paste keeps the clipboard ~0.45 s after)
        tim = {"audio_s": round(dur, 2), "speech_s": round((b - a) / SR, 2), "asr_ms": round((t1 - t0) * 1000),
               "release_to_text_ms": round((t2 - job.t_release) * 1000), "how": how}
        self.results.append((text, tim))
        self.ui("done" if how in ("pasted", "typed") else how, None)
        print(f"{how}: {tim['speech_s']:.1f}s 음성, 인식 {tim['asr_ms']}ms, 뗀 뒤 {tim['release_to_text_ms']}ms"
              + (f"  | {text}" + (f"  (원문: {raw})" if raw != text else "") if self.verbose else ""), flush=True)
        if self.log:
            with open(self.log, "a", encoding="utf-8") as f:
                f.write(f"{time.strftime('%Y-%m-%d %H:%M:%S')}\t{text}\n")

    def _output(self, out, job):
        """Put the text where the focus was at release. Returns pasted / typed / moved / blocked."""
        def same_target():
            return wi.focus_target() == job.target

        # wait (up to 10 s) until no modifier is held, so Ctrl+V does not become Ctrl+Shift+V etc.
        # (also covers the user already holding right Ctrl for the next dictation)
        t_end = time.perf_counter() + 10
        while wi.modifiers_down() and time.perf_counter() < t_end:
            time.sleep(0.02)

        def still_ok():
            return same_target() and not wi.modifiers_down()

        if wi.modifiers_down():
            return "held" if wi.clipboard_set_text(out.rstrip()) else "lost"
        if not same_target():
            return "moved" if wi.clipboard_set_text(out.rstrip()) else "lost"
        try:
            if not job.typing:
                r = wi.paste_text(out, self.restore_after, still_ok,
                                  on_sent=lambda: setattr(self, "_t_sent", time.perf_counter()))
                if r == "pasted":
                    return "pasted"
                if r == "moved":
                    return "moved" if wi.clipboard_set_text(out.rstrip()) else "lost"
                # 'unsafe': the clipboard holds something we cannot put back -> type instead
            if wi.type_unicode(out, still_ok):
                return "typed"
            return "moved" if wi.clipboard_set_text(out.rstrip()) else "lost"  # (part may already be typed)
        except wi.InputBlocked:
            return "blocked" if wi.clipboard_set_text(out.rstrip()) else "lost"


# ---------------------------------------------------------------- overlay + tray
class Overlay:
    """A small pill at the bottom of the screen that never takes focus and lets clicks through.
    Every UI change (overlay and tray icon) happens here, on the Tk thread, in the order it was sent."""
    W, H = 300, 46  # width follows the text (fonts scale with the display DPI)

    def __init__(self, root):
        import tkinter as tk
        import tkinter.font as tkfont

        self.root, self.q = root, queue.Queue()
        self.tray_set = None
        root.overrideredirect(True)
        root.attributes("-topmost", True)
        root.attributes("-alpha", 0.0)
        root.configure(bg="#1f1f1f")
        self.sw, self.sh = root.winfo_screenwidth(), root.winfo_screenheight()
        self.font = tkfont.Font(root=root, family="Malgun Gothic", size=11)
        self.H = max(self.H, self.font.metrics("linespace") + 22)
        self.w = 0
        self.c = tk.Canvas(root, width=self.W, height=self.H, bg="#1f1f1f", highlightthickness=0)
        self.c.pack()
        cy = self.H // 2
        self.dot = self.c.create_oval(16, cy - 7, 30, cy + 7, fill="#e5484d", outline="")
        self.txt = self.c.create_text(42, cy, anchor="w", fill="#f2f2f2", font=self.font, text="")
        self.bar_bg = self.c.create_rectangle(0, cy - 3, 0, cy + 3, fill="#3a3a3a", outline="")
        self.bar = self.c.create_rectangle(0, cy - 3, 0, cy + 3, fill="#4cc38a", outline="")
        self._resize(self.W)
        root.update_idletasks()
        wi.make_overlay(wi.user32.GetParent(root.winfo_id()) or root.winfo_id())
        self.hide_at, self.listening, self.busy = None, False, 0
        root.after(30, self._poll)

    def __call__(self, state, info):  # any thread
        self.q.put((state, info))

    def _resize(self, w):
        if w != self.w:
            self.w = w
            self.root.geometry(f"{w}x{self.H}+{(self.sw - w) // 2}+{self.sh - self.H - 110}")
            self.c.configure(width=w)
            cy = self.H // 2
            self.c.coords(self.bar_bg, w - 94, cy - 3, w - 16, cy + 3)

    def _show(self, text, dot="#e5484d", bar=None, sample=None):
        # stable width while listening (the seconds counter changes every tick): measure a fixed sample
        sample = sample or text
        self._resize(max(self.W, 42 + self.font.measure(sample) + (110 if bar is not None else 20)))
        self.c.itemconfigure(self.txt, text=text)
        self.c.itemconfigure(self.dot, fill=dot)
        st = "normal" if bar is not None else "hidden"
        self.c.itemconfigure(self.bar_bg, state=st)
        self.c.itemconfigure(self.bar, state=st)
        if bar is not None:
            cy, x0 = self.H // 2, self.w - 94
            self.c.coords(self.bar, x0, cy - 3, x0 + 78 * min(1.0, bar), cy + 3)
        self.root.attributes("-alpha", 0.92)
        self.hide_at = None

    def _tray(self):
        if self.tray_set:
            self.tray_set("listen" if self.listening else "busy" if self.busy else "idle")

    def _result(self, text, dot, secs):
        if not self.listening:  # a new recording keeps the overlay
            self._show(text, dot=dot)
            self.hide_at = time.time() + secs

    def _poll(self):
        try:
            while True:
                state, info = self.q.get_nowait()
                if state == "listen":
                    secs, lvl, chord = (tuple(info) + (None,))[:3] if isinstance(info, tuple) else (0.0, 0.0, None)
                    self.listening = True
                    tail = f"  · {chord} 다시 누르면 끝" if chord else ""
                    self._show(f"듣는 중  {secs:4.1f}s" + tail, bar=min(1.0, (lvl * 12) ** 0.6),
                               sample="듣는 중  00.0s" + tail)
                elif state == "busy":
                    self.listening = False
                    self.busy += 1
                    self._show("받아쓰는 중…", dot="#f5a524")
                elif state == "cancel":
                    self.listening = False
                    if not self.busy:
                        self.hide_at = time.time()
                elif state in ("done", "nospeech", "moved", "held", "blocked", "lost", "jobfail", "error"):
                    if state != "error":  # results of a queued job (control-thread errors have no job)
                        self.busy = max(0, self.busy - 1)
                    if state == "done":
                        self._result("입력했습니다", "#4cc38a", 0.6)
                    elif state == "nospeech":
                        self._result("말소리가 없어요", "#8b8b8b", 0.9)
                    elif state == "moved":
                        self._result("창이 바뀌어 클립보드에 넣었어요 (Ctrl+V)", "#f5a524", 3.0)
                    elif state == "held":
                        self._result("키가 눌려 있어 클립보드에 넣었어요 (Ctrl+V)", "#f5a524", 3.0)
                    elif state == "lost":
                        self._result("입력도 클립보드 저장도 못 했어요", "#e5484d", 4.0)
                    elif state == "blocked":
                        self._result("이 창에는 입력할 수 없어요 · 클립보드에 넣음", "#f5a524", 3.0)
                    else:
                        if state == "error":  # control-thread errors end the recording; a job error does not
                            self.listening = False
                        self._result(f"오류: {str(info)[:26]}", "#8b8b8b", 3.0)
                        print(f"오류: {info}", file=sys.stderr, flush=True)
                elif state == "ready":
                    self._result(f"받아쓰기 준비됨 · {info}", "#3d66ea", 4.0)
                elif state == "capture":
                    self.listening = False
                    if info == "toggle":
                        self._show("켜고 끄기에 쓸 키를 누르세요 (1~2개 함께)  (Esc 취소)", dot="#3d66ea")
                    else:
                        self._show("단축키로 쓸 키를 누르세요  (Esc 취소)", dot="#3d66ea")
                elif state == "capturebad":
                    self._show(f"{info} 은(는) 글자가 입력돼 못 써요 · 다른 키", dot="#f5a524")
                elif state == "capturesame":
                    self._show(f"{info} 은(는) 다른 모드에서 쓰는 키예요 · 다른 키", dot="#f5a524")
                elif state == "chordset":
                    self._result("켜고 끄기 모드 끔" if info == "끔" else f"켜고 끄기: {info} 한 번 누르면 시작, 다시 누르면 끝",
                                 "#4cc38a", 3.0)
                elif state == "capturecancel":
                    self._result("단축키 변경 취소", "#8b8b8b", 1.2)
                elif state == "keyset":
                    self._result(f"단축키: {info} 길게 누르고 말하기", "#4cc38a", 2.5)
                elif state == "quit":
                    self.root.quit()
                    return
                self._tray()
        except queue.Empty:
            pass
        if self.hide_at and time.time() >= self.hide_at:
            self.root.attributes("-alpha", 0.0)
            self.hide_at = None
        self.root.after(30, self._poll)


def tray_icon(app, overlay, replacements, device_name, save=lambda: None):
    try:
        import pystray
        from PIL import Image
    except ImportError:
        print("(pystray/pillow 가 없어 트레이 아이콘 없이 실행합니다 — 끝내려면 이 창에서 Ctrl+C)", file=sys.stderr)
        return None, None

    assets = HERE / "assets"
    imgs = {s: Image.open(assets / f).convert("RGBA")
            for s, f in [("idle", "tray_idle.png"), ("listen", "tray_rec.png"), ("busy", "tray_busy.png")]}

    def toggle(attr):
        def f(icon, item):
            setattr(app, attr, not getattr(app, attr))
            save()
        return f

    def set_typing(v):
        def f(icon, item):
            app.typing = v
            save()
        return f

    def preset(keys):
        def f(icon, item):
            app.set_keys(keys)  # the control thread applies it, says so, and calls on_change (save)
        return f

    def is_preset(keys):
        return lambda item: set(app.keys) == set(keys)

    def custom_label(item):
        if any(set(app.keys) == set(k) for k, _ in PRESETS):
            return "다른 키 지정… (누르는 키로)"
        return f"다른 키 지정… (지금: {keys_name(app.keys)})"

    hotkeys = pystray.Menu(
        *[pystray.MenuItem(name, preset(k), checked=is_preset(k), radio=True) for k, name in PRESETS],
        pystray.Menu.SEPARATOR,
        pystray.MenuItem(custom_label, lambda i, it: app.capture_key(),
                         checked=lambda item: not any(set(app.keys) == set(k) for k, _ in PRESETS), radio=True),
    )

    def chord_preset(chord):
        def f(icon, item):
            app.set_chord(chord)
        return f

    def is_chord(chord):
        return lambda item: tuple(app.chord) == tuple(frozenset(g) for g in chord)

    def chord_custom_label(item):
        if app.chord in ((), DEFAULT_CHORD):
            return "다른 키 지정… (1~2개 키를 함께 누르기)"
        return f"다른 키 지정… (지금: {chord_name(app.chord)})"

    toggles = pystray.Menu(
        pystray.MenuItem(chord_name(DEFAULT_CHORD), chord_preset(DEFAULT_CHORD), checked=is_chord(DEFAULT_CHORD),
                         radio=True),
        pystray.MenuItem("끄기", chord_preset(()), checked=is_chord(()), radio=True),
        pystray.Menu.SEPARATOR,
        pystray.MenuItem(chord_custom_label, lambda i, it: app.capture_key("toggle"),
                         checked=lambda item: app.chord not in ((), DEFAULT_CHORD), radio=True),
    )

    def toggle_autostart(icon, item):
        try:
            set_autostart(not autostart_enabled())
        except OSError as e:
            overlay("error", e)

    def open_replacements(icon, item):
        try:
            p = Path(replacements)
            if not p.exists():
                p.write_text("# 잘못 나온 말 => 바꿀 말\n", encoding="utf-8")
            os.startfile(p)
        except OSError as e:
            overlay("error", e)

    menu = pystray.Menu(
        pystray.MenuItem(lambda item: f"{keys_name(app.keys)} 길게 누르고 말하기 ({device_name})", None,
                         enabled=False),
        pystray.MenuItem(lambda item: f"{chord_name(app.chord)} 한 번 누르면 시작, 다시 누르면 끝", None,
                         enabled=False, visible=lambda item: bool(app.chord)),
        pystray.MenuItem("단축키 (길게 누르기)", hotkeys),
        pystray.MenuItem("켜고 끄기 키 (한 번 누르기)", toggles),
        pystray.Menu.SEPARATOR,
        pystray.MenuItem("군말·반복 지우기", toggle("clean"), checked=lambda i: app.clean),
        pystray.MenuItem("끝에 띄어쓰기 붙이기", toggle("space"), checked=lambda i: app.space),
        pystray.MenuItem("넣는 방식: 붙여넣기 (빠름)", set_typing(False), checked=lambda i: not app.typing, radio=True),
        pystray.MenuItem("넣는 방식: 글자 입력 (클립보드 안 씀)", set_typing(True), checked=lambda i: app.typing,
                         radio=True),
        pystray.MenuItem("바꾸기 사전 열기", open_replacements),
        pystray.MenuItem("Windows 시작 시 자동 실행", toggle_autostart, checked=lambda i: autostart_enabled()),
        pystray.Menu.SEPARATOR,
        pystray.MenuItem(f"soritype {__version__}", None, enabled=False),
        pystray.MenuItem("종료", lambda i, it: (i.stop(), overlay("quit", None))),
    )
    tip = lambda: f"soritype {__version__} — {keys_name(app.keys)} 길게" + \
        (f" · {chord_name(app.chord)} 켜고 끄기" if app.chord else "")
    icon = pystray.Icon("voice_dictate", imgs["idle"], tip(), menu)
    threading.Thread(target=icon.run, daemon=True, name="tray").start()
    cur = {"s": "idle"}

    def set_state(s):  # called on the Tk thread only (Overlay._poll), so updates never race
        title = tip()
        if icon.title != title:
            try:
                icon.title = title
            except Exception:
                pass
        if s != cur["s"]:
            try:
                icon.icon = imgs[s]
                cur["s"] = s
            except Exception:
                pass
    return icon, set_state


RUN_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
RUN_NAME = "soritype"


def autostart_command():
    pyw = Path(sys.executable).with_name("pythonw.exe")
    return f'"{pyw}" -s "{HERE / "dictate.py"}"'


def autostart_enabled():
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_KEY) as k:
            v, _ = winreg.QueryValueEx(k, RUN_NAME)
        return str(HERE / "dictate.py").lower() in str(v).lower()
    except OSError:
        return False


def set_autostart(on):
    """Start with Windows (this user only, no admin): HKCU ... CurrentVersion Run, value soritype."""
    import winreg
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_KEY, 0, winreg.KEY_SET_VALUE) as k:
        if on:
            winreg.SetValueEx(k, RUN_NAME, 0, winreg.REG_SZ, autostart_command())
        else:
            try:
                winreg.DeleteValue(k, RUN_NAME)
            except FileNotFoundError:
                pass


def load_settings(path):
    try:
        with open(path, encoding="utf-8-sig") as f:  # tolerate a BOM (edited in Notepad)
            d = json.load(f)
        if "keys" in d:
            d["keys"] = [int(k) for k in d["keys"] if wi.hotkey_ok(int(k))] or None
        if "toggle" in d:  # [[vk, ...], ...]; [] = off
            d["toggle"] = tuple(tuple(int(k) for k in g if wi.hotkey_ok(int(k))) for g in d["toggle"])
            d["toggle"] = tuple(g for g in d["toggle"] if g)
        return d
    except (OSError, ValueError, TypeError):
        return {}


def save_settings(path, d):
    try:
        tmp = f"{path}.tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(d, f, ensure_ascii=False, indent=1)
        os.replace(tmp, path)
    except OSError as e:
        print(f"설정 저장 실패: {e}", file=sys.stderr)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--version", action="version", version=f"soritype {__version__}")
    ap.add_argument("--device", choices=["cpu", "cuda", "dml"], default=None)
    ap.add_argument("--model", default=None)
    ap.add_argument("--threads", type=int, default=None)
    ap.add_argument("--mic", type=int, default=None)
    ap.add_argument("--list-devices", action="store_true")
    ap.add_argument("--hold", type=float, default=0.3, help="seconds the key must be held before listening")
    ap.add_argument("--key", default=None,
                    help="hotkey virtual-key code(s) in hex, comma separated (default A3,19 = right Ctrl / Hanja); "
                         "usually picked from the tray menu instead")
    ap.add_argument("--toggle", default=None,
                    help="toggle-mode chord: key groups joined by +, codes in hex, e.g. A3,19+5B,5C (default: "
                         "right Ctrl + Win), or off; usually picked from the tray menu instead")
    ap.add_argument("--type", action="store_true", help="type key events instead of pasting")
    ap.add_argument("--no-clean", action="store_true", help="keep fillers and repeats")
    ap.add_argument("--no-space", action="store_true", help="do not add a space after the text")
    ap.add_argument("--restore-delay", type=float, default=0.45,
                    help="seconds between Ctrl+V and putting the old clipboard back (raise for slow apps)")
    ap.add_argument("--replacements", default=str(HERE / "replacements.txt"))
    ap.add_argument("--log", default=None, help="append every dictated line to this file")
    ap.add_argument("--verbose", action="store_true", help="also print the dictated text in the console")
    ap.add_argument("--settings", default=str(HERE / "settings.json"), help="tray menu choices are kept here")
    ap.add_argument("--autostart", choices=["on", "off"], help="start with Windows or not, then exit")
    args = ap.parse_args()

    if args.autostart:
        set_autostart(args.autostart == "on")
        print(f"자동 실행: {'켬' if autostart_enabled() else '끔'}")
        return

    if args.list_devices:
        import sounddevice as sd
        print(sd.query_devices())
        return
    lock = wi.single_instance("Local\\voice_asr_dictate")
    if not lock:
        msg = "soritype 받아쓰기가 이미 실행 중입니다.\n작업 표시줄 오른쪽의 트레이 아이콘(마이크)을 확인하세요."
        if sys.stderr is None:  # pythonw (Start menu / autostart): no console, so say it in a message box
            import ctypes
            ctypes.windll.user32.MessageBoxW(None, msg, "soritype 받아쓰기", 0x40 | 0x40000)  # info, topmost
        else:
            print(msg, file=sys.stderr)
        return
    try:
        import ctypes
        ctypes.windll.shcore.SetProcessDpiAwareness(1)
    except Exception:
        pass

    print("모델 불러오는 중…", file=sys.stderr, flush=True)
    asr = ASR(args.model, device=args.device, threads=args.threads) if args.model else \
        open_default(args.device, args.threads)
    for _ in range(2):
        asr.transcribe(np.zeros(SR, np.float32))  # warm-up (CUDA kernels, allocator)
    gpu = asr.device == "CUDAExecutionProvider"
    if gpu:  # the CUDA libraries keep ~0.7 GB of start-up pages in RAM that inference never touches again
        wi.trim_memory()
        asr.transcribe(np.zeros(SR, np.float32))  # bring back what inference does use: no slower first dictation
    device_name = "GPU" if asr.device == "CUDAExecutionProvider" else \
        "DirectML" if asr.device == "DmlExecutionProvider" else "CPU"

    import tkinter as tk

    st = load_settings(args.settings)
    keys = [int(k, 16) for k in args.key.split(",")] if args.key else st.get("keys") or DEFAULT_KEYS
    if args.toggle:
        chord = () if args.toggle == "off" else \
            tuple(tuple(int(k, 16) for k in g.split(",")) for g in args.toggle.split("+"))
    else:
        chord = st.get("toggle", DEFAULT_CHORD)
    root = tk.Tk()
    overlay = Overlay(root)
    app = App(asr, Mic(args.mic), Cleaner(args.replacements), keys=keys, hold=args.hold, chord=chord,
              typing=args.type or st.get("typing", False), clean=not args.no_clean and st.get("clean", True),
              space=not args.no_space and st.get("space", True), log=args.log,
              verbose=args.verbose, ui=overlay, restore_after=args.restore_delay, trim_idle=gpu,
              keep_warm=gpu)

    def save():
        save_settings(args.settings, {"keys": sorted(app.keys), "toggle": [sorted(g) for g in app.chord],
                                      "typing": app.typing, "clean": app.clean, "space": app.space})
    app.on_change = save
    hook = wi.KeyHook(app.on_key).start()
    icon, overlay.tray_set = tray_icon(app, overlay, args.replacements, device_name, save)
    overlay("ready", f"{keys_name(app.keys)} 길게 누르고 말하기" +
            (f" · {chord_name(app.chord)} 켜고 끄기" if app.chord else ""))
    print(f"준비됨 — 모델 {asr.model_dir.name} ({device_name}). {keys_name(app.keys)} 을 누른 채 말하고 떼세요"
          + (f", 또는 {chord_name(app.chord)} 을 한 번 눌러 시작하고 다시 눌러 끝내세요" if app.chord else "")
          + ". 끝내기: 트레이 아이콘 → 종료" + ("" if icon else " / Ctrl+C"), file=sys.stderr, flush=True)

    def poll_ctrl_c():
        root.after(200, poll_ctrl_c)  # lets Python see Ctrl+C while Tk's loop runs
    poll_ctrl_c()
    try:
        root.mainloop()
    except KeyboardInterrupt:
        pass
    hook.stop()
    if icon:
        icon.stop()


if __name__ == "__main__":
    try:
        main()
    except Exception as e:
        if sys.stderr is None:  # pythonw: no console, so show startup errors in a message box
            import ctypes
            ctypes.windll.user32.MessageBoxW(None, f"{type(e).__name__}: {e}", "받아쓰기 시작 실패", 0x10)
        raise
