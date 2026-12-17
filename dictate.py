"""Push-to-talk dictation for Windows: hold the right Ctrl key, speak, release -> the text is typed at the cursor.
(Hotkeys and the rest are set in the settings window: tray icon -> 설정…, or a left click on it; kept in
settings.json.)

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
Once a day the version number of the latest release is fetched from GitHub (updater.py; off in the settings window).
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
import updater  # noqa: E402
import win_input as wi  # noqa: E402

__version__ = "1.5.0"  # installer/build.ps1 reads this: bump it here for every release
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


# Keyboard: on Korean 103/106-key keyboards 한/영 and 한자 send no key-up (see win_input.NO_UP_KEYS). "auto" tells
# such a key by its scan code (and by a key-up seen after all); the other two force either reading.
KEYBOARD_MODES = [("auto", "자동 (추천)"), ("normal", "일반 키보드"), ("noup", "한/영·한자 키에서 뗌 신호가 없는 키보드")]
SHOW_EVENT = "Local\\soritype_show_settings"  # set by a second launch: the running app opens its settings
DEFAULT_MIC = "Windows 기본 마이크"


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

    def set_device(self, device):
        """Use another microphone (None = the default one) from the next start on. Not while recording."""
        old, self.device = self.device, device
        try:
            self.rate = self._probe()
        except Exception:
            self.device = old
            raise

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
                 trim_idle=False, keep_warm=False, keyboard="auto"):
        self.asr, self.mic, self.cleaner, self.hold = asr, mic, cleaner, hold
        self.keys = frozenset(keys)
        self.chord = tuple(frozenset(g) for g in chord)  # toggle mode; () = off
        self.down = {}  # vk -> time it went down (to tell a fresh press from auto-repeat)
        # 한/영 / 한자 keys that send no key-up (they are held while they auto-repeat):
        self.kbd = keyboard if keyboard in dict(KEYBOARD_MODES) else "auto"
        self.rep_delay, self.rep_every = wi.key_repeat()
        self.hk, self.saw_up, self.nu_type = {}, set(), {}  # hook thread: latest down; key-up seen; no-key-up press
        self.last, self.trn, self.cand = {}, set(), None  # control thread: latest down; auto-repeating; see _on_event
        self.capture_for, self.cap = "hold", []
        # microphone: picked in the settings (name, None = the default one), in use, waiting for the recording to end
        self.mic_name = self.mic_used = self.mic_want = None
        self.mic_prev = None  # (device, name) before the latest switch, until the new one has opened
        self.foc = None  # focus at the hold key's latest auto-repeat, as the hook saw it (see _no_up_released)
        self.pend_first = {}  # vk -> ("first" down of a key held on, keys held then), till an auto-repeat tells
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
    def on_key(self, kind, vk, t=None, scan=None):
        """Returns True to keep the key event from Windows: auto-repeat of a 한/영 / 한자 hold key (the IME switches
        the input language on every one). The downs of a key without key-up go on as "down" (a press), "first"
        (its first auto-repeat, or a new press: the control thread tells) or "repeat"."""
        t = t or time.perf_counter()
        keep, ev = False, None
        if vk in wi.NO_UP_KEYS:
            if kind == "up":
                self.saw_up.add((vk, scan))  # this key does send key-ups (by scan code: another key may map to vk)
                self.hk.pop(vk, None)
            else:
                prev, pk = self.hk.get(vk, (None, None))
                nu = self.nu_type[vk] = self._no_up_key(vk, scan)
                what = "press"
                if prev is None or t - prev > self._first_wait():
                    self.rep_delay, self.rep_every = wi.key_repeat()  # a new press (the user may change these)
                elif not nu:  # it sends key-ups: a down while it is still down is auto-repeat
                    what, keep = "repeat", vk in self.keys
                elif t - prev <= self._gap() and pk in ("first", "repeat"):
                    # auto-repeat = downs close together, once it has started (rep_delay after the press: a down
                    # right after a press is another press; a person presses ~0.15 s apart at the quickest)
                    what = kind = "repeat"
                    keep = vk in self.keys
                elif pk in ("press", "first") and t - prev >= 0.6 * self.rep_delay:
                    what = kind = "first"  # (after a "first" that was a new press, its own first repeat)
                self.hk[vk] = (t, what)
                if nu:  # its release is told later: where the user was typing at this down goes with it
                    ev = (kind, vk, t, wi.focus_target())
        self.events.put(ev or (kind, vk, t))
        return keep

    def set_keyboard(self, mode):  # any thread
        self.kbd = mode if mode in dict(KEYBOARD_MODES) else "auto"
        self.on_change()

    def set_mic(self, device, name):  # any thread; applied between recordings
        self.events.put(("setmic", (device, name), time.perf_counter()))

    # 한/영 / 한자 keys that send no key-up: held = still auto-repeating
    def _no_up_key(self, vk, scan):
        """Hook thread: does this down of vk (한/영 / 한자) come from a key that never sends a key-up?"""
        if self.kbd == "normal":
            return False
        if self.kbd == "noup":
            return True
        return scan in wi.NO_UP_SCANS and (vk, scan) not in self.saw_up

    def _gap(self):
        """Auto-repeat comes at most this far apart: 0.1 s at the usual (fastest) repeat rate. At most 0.15 s, the
        quickest a person presses twice: with Windows set to repeat slower than ~7 times a second a hold of a key
        without key-up cannot be told from tapping it, and the taps win (the key keeps working as 한/영 / 한자)."""
        return min(0.15, max(0.08, 3 * self.rep_every))

    def _first_wait(self):  # the first auto-repeat comes this long after the press at the latest
        return 1.2 * self.rep_delay + 0.15

    def _nu(self, vk):  # vk's latest press came from a key that never sends a key-up
        return self.nu_type.get(vk, False)

    def _no_up(self):
        return self._nu(self.down_vk)

    def _held(self, vk, now):
        """vk is held, by our record of key events. A key that sends no key-up: while it auto-repeats (before
        its first repeat: until that is overdue)."""
        if vk not in self.down:
            return False
        if not self._nu(vk):
            return True
        return now - self.last.get(vk, self.down[vk]) <= (self._gap() if vk in self.trn else self._first_wait())

    def _no_up_released(self, st):
        """The hold key without key-up stopped auto-repeating, or was pressed anew: let go after its latest down."""
        vk = self.down_vk
        if st == "recording":
            self._submit(self.last.get(vk, time.perf_counter()), self.foc)
        else:
            self._cancel()
        self.down.pop(vk, None)
        self.trn.discard(vk)
        self.cand = None
        self.state = "idle"

    def _resolve_cand(self):
        """No auto-repeat after the candidate down: it was a new press, and the one before a short tap."""
        vk, self.cand = self.down_vk, None
        self._stop_mic()
        self.down[vk] = self.t_down = self.last[vk]
        self._start_mic()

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
        d = self._state_deadline()
        if self.pend_first:
            p = min(t0 for t0, _ in self.pend_first.values()) + self._gap() + 0.005
            d = p if d is None else min(d, p)
        return d

    def _state_deadline(self):
        if self.state == "pending":
            if self._no_up() and self.cand is not None:  # is auto-repeat following it?
                return self.cand + self._gap() + 0.005
            if self._no_up() and self.down_vk not in self.trn and self.t_down + self.hold <= time.perf_counter():
                return self.t_down + self._first_wait() + 0.005  # no auto-repeat yet: a short tap, once overdue
            return self.t_down + self.hold
        if self.state == "recording" and self._no_up():  # released = auto-repeat stopped
            return min(self.next_tick, self.last.get(self.down_vk, 0.0) + self._gap() + 0.005)
        if self.state in ("recording", "toggled"):
            return self.next_tick
        if self.state == "capture":
            if any(self._nu(k) for k in self.cap):  # watch for the release of a key without key-up
                return min(self.capture_until, time.perf_counter() + 0.05)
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

    def _apply_mic(self):
        """The microphone picked in the settings. If it cannot be used: back to the one in use, and say so."""
        want, self.mic_want = self.mic_want, None
        if want is None or not hasattr(self.mic, "set_device"):
            return
        try:
            prev = (getattr(self.mic, "device", None), self.mic_used)
            self.mic.set_device(want[0])
            self.mic_used = want[1]
            if self.mic_prev is None:  # the last one that opened (not one picked since that never did)
                self.mic_prev = prev
        except Exception as e:
            self.mic_name = self.mic_used
            self.on_change()
            self.ui("error", f"마이크를 못 열어요: {e}")

    def _start_mic(self):
        if self.mic_want is not None:  # picked while recording
            self._apply_mic()
        try:
            self.mic.start()
        except Exception as e:
            if self.mic_prev is None:
                raise
            (dev, name), self.mic_prev = self.mic_prev, None  # the one just picked does not open: the one before
            self.mic.set_device(dev)
            self.mic_used = self.mic_name = name
            self.on_change()
            print(f"마이크를 못 열어 전에 쓰던 마이크로 듣습니다: {e}", file=sys.stderr, flush=True)
            self.mic.start()
        self.mic_prev = None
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

    def _released_unseen(self, now):
        """The key is up but no key-up event is waiting: the hook missed it (lock screen, UAC, admin window).
        Order matters: the hook queues the event before Windows updates the async key state.
        한/영 / 한자: from our record of key events (on keyboards that send no key-up their async state stays down)."""
        up = not any(self._held(k, now) if k in wi.NO_UP_KEYS else self.key_down(k) for k in self.keys)
        return up and self.events.empty()

    def _cancel(self):
        self._stop_mic()
        if self.state in ("recording", "toggled"):
            self.ui("cancel", None)

    def _chord_hit(self, vk, fresh, t):
        """vk just went down (not auto-repeat) and completes the toggle chord. The other keys come from our own
        record of key events, in event order: the async key state can already show a key whose event is still
        queued, which would let one press both start and stop."""
        if not (fresh and self.chord) or vk not in self.chord_keys():
            return False
        return all(any(self._held(k, t) for k in g) for g in self.chord)

    def _mask_chord(self):
        """Releasing Win / Alt of the chord must not open the Start menu / menu bar; 한/영 must not switch."""
        try:
            held = [k for k in self.chord_keys() if self._held(k, time.perf_counter())]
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

    def _submit(self, now, target=None):
        target = target or wi.focus_target()  # before anything slow: where the user was typing when they let go
        self.ui("busy", None)  # before the job exists, so its result can never arrive first
        audio = self._stop_mic()
        self.jobs.put(Job(audio, now, target, self.typing, self.clean, self.space, self._vad_rest(audio)))
        self.trim_due, self.last_active = self.trim_idle, now

    def _on_event(self, kind, vk, t, focus=None):
        st = self.state
        if kind == "setmic":
            self.mic_want, self.mic_name = vk, vk[1]
            self.on_change()
            if st not in ("pending", "recording", "toggled"):  # (otherwise when the next recording starts)
                self._apply_mic()
            return
        if kind in ("capture", "setkeys", "setchord"):
            self.pend_first.clear()  # (a press from before this must not count after it)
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
        if st == "pending" and self.cand is not None and t > self.cand + self._gap():
            self._resolve_cand()  # as of this event, which came later
        if kind in ("repeat", "first") or (kind == "down" and self._nu(vk)):  # 한/영 / 한자 without key-up
            if kind == "first" and vk == self.down_vk and st == "pending" and vk not in self.trn:
                # The first auto-repeat (passed on to Windows: with the press, 한/영 switched twice = unchanged) or
                # a new press: only the auto-repeat right after it tells. See _tick.
                self.cand = self.last[vk] = t
                return
            if kind == "first" and self._held(vk, t):
                # A key held on (one of the chord, say): its first auto-repeat or a new press. The auto-repeat right
                # after it tells; till then it counts as held. See _tick.
                self.last[vk] = t
                self.pend_first[vk] = (t, {k for k in self.down if k != vk and self._held(k, t)})
                return
            if kind == "repeat":  # its auto-repeat (on_key told it)
                self.pend_first.pop(vk, None)  # (the "first" before it was its first auto-repeat)
                if vk not in self.down:
                    return  # held on from a press we already let go of: not a new press
                self.trn.add(vk)
                if vk == self.down_vk:
                    self.cand = None  # the down before was the first auto-repeat: it is held
                    self.foc = focus
                kind = "down"
            else:  # a new press: the last one ended without a key-up
                kind = "down"
                if vk == self.down_vk and st in ("pending", "recording"):
                    self._no_up_released(st)
                    st = self.state
                self.down.pop(vk, None)
                self.trn.discard(vk)
            self.last[vk] = t
        fresh = kind == "down" and vk not in self.down
        if kind == "down":
            self.down.setdefault(vk, t)
        else:
            self.down.pop(vk, None)
        if st == "capture":
            self._on_capture(kind, vk, fresh)
            return
        if st == "toggled":  # listening hands-free: only the chord (stop) and Esc (cancel) matter
            if self._chord_hit(vk, fresh, t):
                self._mask_chord()
                self._submit(t)
                self.state = "combo"  # idle once the keys are up
            elif fresh and vk == 0x1B:
                self._cancel()
                self.state = "idle"
            return
        if st in ("idle", "pending", "recording") and self._chord_hit(vk, fresh, t) and \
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
                        self.state, self.t_down, self.down_vk, self.cand = "pending", t, vk, None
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
        if self.pend_first and self.events.empty():
            for vk, (t0, held) in list(self.pend_first.items()):
                if now > t0 + self._gap():  # no auto-repeat after it: it was a new press, with the keys held then
                    del self.pend_first[vk]
                    gone = {k: t0 for k in held if k not in self.down}
                    self.down.update(gone)
                    try:
                        self._on_event("down", vk, t0)
                    finally:
                        for k in gone:
                            if self.down.get(k) == t0:
                                del self.down[k]
        st = self.state
        if st in ("pending", "recording", "toggled"):
            self._feed_vad()
        elif st == "idle" and self.trim_due and now >= self.last_active + IDLE_TRIM_SECONDS:
            self.trim_due = False
            wi.trim_memory()
            self.jobs.put(None)  # warm-up on the ASR thread: brings back the pages inference needs
        if self.down and self.events.empty():  # forget keys whose release the hook missed (not just-pressed ones)
            for k, t0 in list(self.down.items()):
                if (not self._held(k, now)) if self._nu(k) else (now - t0 > 0.5 and not self.key_down(k)):
                    del self.down[k]
                    self.trn.discard(k)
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
        if st == "capture" and self.capture_for == "toggle" and self.events.empty():
            gone = [k for k in self.cap if self._nu(k) and not self._held(k, now)]
            if gone:  # a key without key-up stopped auto-repeating: its release decides, as a key-up would
                self._on_capture("up", gone[0], False)
            return
        if st == "pending" and self.cand is not None and now > self.cand + self._gap() and self.events.empty():
            self._resolve_cand()
        if st == "pending" and now >= self.t_down + self.hold:
            if self._released_unseen(now):
                self._cancel()
                self.state = "idle"
            elif self._no_up() and (self.down_vk not in self.trn or self.cand is not None):
                pass  # not auto-repeating (yet): a hold cannot be told from a tap (한/영: just a switch) till then
            else:
                self.state, self.next_tick = "recording", now
                st = "recording"
                try:
                    if self.down_vk in wi.MENU_KEYS:  # Alt / Win: their release must not open a menu
                        self.tap(0xE8)
                    elif self.down_vk == wi.VK_HANGUL and not self._no_up():
                        # it switched the input language on the way down: undo. (A key without key-up: its first
                        # auto-repeat, passed on, already switched it back.)
                        self.tap(wi.VK_HANGUL)
                except wi.InputBlocked:
                    pass
        if st == "recording" and self._no_up() and not self._held(self.down_vk, now) and self.events.empty():
            self._no_up_released(st)  # it stopped auto-repeating: let go (its key-up never comes)
            return
        if st == "recording" and now >= self.next_tick:
            self.next_tick = now + TICK
            if self._released_unseen(now):
                self._cancel()  # we never saw the release: do not type audio nobody confirmed
                self.state = "idle"
            elif self.mic.seconds() >= MAX_SECONDS:
                self._submit(now)
                self.state = "maxed"  # ignore the rest of this hold
            else:
                self.ui("listen", (self.mic.seconds(), self.mic.level))
        elif st in ("combo", "maxed") and self._released_unseen(now):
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
        self.tray_set = self.on_settings = None  # set by main()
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
                elif state == "settings":  # info: the tab to show, or None
                    if self.on_settings:
                        try:
                            self.on_settings(info)
                        except Exception as e:  # never stop this loop
                            print(f"설정 창 오류: {e}", file=sys.stderr, flush=True)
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


def tray_icon(app, overlay, replacements, device_name, upd=None):
    try:
        import pystray
        from PIL import Image
    except ImportError:
        print("(pystray/pillow 가 없어 트레이 아이콘 없이 실행합니다 — 끝내려면 이 창에서 Ctrl+C)", file=sys.stderr)
        return None, None

    assets = HERE / "assets"
    imgs = {s: Image.open(assets / f).convert("RGBA")
            for s, f in [("idle", "tray_idle.png"), ("listen", "tray_rec.png"), ("busy", "tray_busy.png")]}

    def open_dict(icon, item):
        try:
            open_replacements(replacements)
        except OSError as e:
            overlay("error", e)

    def new_version():  # (kept while a re-check runs or fails: only a check that finds none clears it)
        s = upd.status() if upd else None
        return s["info"]["version"] if s and s["info"] else None

    menu = pystray.Menu(
        pystray.MenuItem(lambda item: f"새 버전 {new_version()} 업데이트…", lambda i, it: overlay("settings", "update"),
                         visible=lambda item: new_version() is not None),
        pystray.MenuItem(lambda item: f"{keys_name(app.keys)} 길게 누르고 말하기 ({device_name})", None,
                         enabled=False),
        pystray.MenuItem(lambda item: f"{chord_name(app.chord)} 한 번 누르면 시작, 다시 누르면 끝", None,
                         enabled=False, visible=lambda item: bool(app.chord)),
        pystray.Menu.SEPARATOR,
        pystray.MenuItem("설정…", lambda i, it: overlay("settings", None), default=True),  # also a left click
        pystray.MenuItem("바꾸기 사전 열기", open_dict),
        pystray.Menu.SEPARATOR,
        pystray.MenuItem("종료", lambda i, it: (i.stop(), overlay("quit", None))),
    )
    tip = lambda: f"soritype {__version__} — {keys_name(app.keys)} 길게" + \
        (f" · {chord_name(app.chord)} 켜고 끄기" if app.chord else "")
    icon = pystray.Icon("voice_dictate", imgs["idle"], tip(), menu)
    threading.Thread(target=icon.run, daemon=True, name="tray").start()
    cur = {"s": "idle", "menu": (frozenset(app.keys), tuple(app.chord), new_version())}

    def set_state(s):  # called on the Tk thread only (Overlay._poll), so updates never race
        title = tip()
        if icon.title != title:
            try:
                icon.title = title
            except Exception:
                pass
        menu = (frozenset(app.keys), tuple(app.chord), new_version())
        if menu != cur["menu"]:  # keys set in the settings window, a new version: pystray rebuilds it only on a click
            try:
                icon.update_menu()
                cur["menu"] = menu
            except Exception:
                pass
        if s != cur["s"]:
            try:
                icon.icon = imgs[s]
                cur["s"] = s
            except Exception:
                pass
    def notify(version):  # any thread
        try:
            icon.notify(f"새 버전 {version} 이 나왔습니다. 트레이 아이콘을 눌러 업데이트하세요.", "soritype")
        except Exception as e:
            print(f"알림 실패: {e}", file=sys.stderr, flush=True)
    icon.soritype_notify = notify
    return icon, set_state


def open_replacements(path):
    """Open the replacement list in the default text editor (made first if missing). Raises OSError."""
    p = Path(path)
    if not p.exists():
        p.write_text("# 잘못 나온 말 => 바꿀 말\n", encoding="utf-8")
    os.startfile(p)


def input_devices():
    """[(index, name)]: the microphones on the host API of the default one (MME on Windows), without its sound
    mapper (= the default). Fixed while the app runs: PortAudio lists the devices once, at start."""
    try:
        import sounddevice as sd
        api = sd.query_devices(kind="input")["hostapi"]
        devs = [(i, d["name"]) for i, d in enumerate(sd.query_devices())
                if d["hostapi"] == api and d["max_input_channels"] > 0
                and not any(m in d["name"] for m in ("Sound Mapper", "사운드 매퍼"))]
        return list(zip([i for i, _ in devs], unique_names([n for _, n in devs])))
    except Exception:
        return []


def unique_names(names):
    """Two microphones of the same model: "name", "name (2)" (a number no other device is named with)."""
    taken, seen, out = set(names), set(), []
    for n in names:
        if n in seen:
            k = 2
            while f"{n} ({k})" in taken:
                k += 1
            n = f"{n} ({k})"
            taken.add(n)
        seen.add(n)
        out.append(n)
    return out


class SettingsWindow:
    """Every setting in one window, on the Tk thread (tray icon -> 설정…). A change applies at once and is saved:
    there is no OK button. The window only shows and sets App's state; _sync keeps it in step with the app (a key
    picked by pressing it, the tray, the keyboard)."""
    WRAP = 580  # width of the notes at 96 DPI

    def __init__(self, root, app, mics, replacements, about, save, overlay, upd=None):
        self.root, self.app, self.mics, self.replacements = root, app, mics, replacements
        self.about, self.save, self.overlay, self.upd = about, save, overlay, upd
        self.win, self.w, self.vals, self.job, self.picked, self.tabs = None, {}, {}, None, {}, None

    def show(self, tab=None):
        if self.win is None or not self.win.winfo_exists():
            try:
                self._build()
            except Exception:
                self.close()  # no half-built window left to show next time
                raise
        w = self.win
        w.deiconify()
        w.lift()
        w.attributes("-topmost", True)  # in front of the window the tray menu was opened over, then normal again
        self.root.after(400, lambda: w.winfo_exists() and w.attributes("-topmost", False))
        if tab in self.w and self.tabs is not None:
            self.tabs.select(self.w[tab])
        w.focus_force()

    def close(self):
        w, self.win = self.win, None
        if self.job is not None:
            self.root.after_cancel(self.job)
            self.job = None
        if w is not None:
            w.destroy()

    # what to show
    def _hold_items(self):
        a = self.app
        names = [n for _, n in PRESETS]
        i = next((j for j, (k, _) in enumerate(PRESETS) if set(k) == set(a.keys)), None)
        if i is None:
            names.append(f"{keys_name(a.keys)} (직접 지정)")
            i = len(names) - 1
        return names, i

    def _toggle_items(self):
        a = self.app
        names = [chord_name(DEFAULT_CHORD), "쓰지 않음"]
        if tuple(a.chord) == DEFAULT_CHORD:
            return names, 0
        if not a.chord:
            return names, 1
        return names + [f"{chord_name(a.chord)} (직접 지정)"], 2

    def _keyboard_items(self):
        modes = [m for m, _ in KEYBOARD_MODES]
        return [n for _, n in KEYBOARD_MODES], modes.index(self.app.kbd) if self.app.kbd in modes else 0

    def _mic_items(self):
        a = self.app
        names = [DEFAULT_MIC] + [n for _, n in self.mics]
        if a.mic_name is None:
            return names, 0
        if a.mic_name in names[1:]:
            return names, names.index(a.mic_name, 1)
        return names + [f"{a.mic_name} (연결 안 됨 · 기본 마이크로 듣는 중)"], len(names)

    # what a choice does
    def _pick_hold(self, i):
        if 0 <= i < len(PRESETS):
            self.app.set_keys(PRESETS[i][0])  # the control thread applies it, says so and saves

    def _pick_toggle(self, i):
        if i in (0, 1):
            self.app.set_chord(DEFAULT_CHORD if i == 0 else ())

    def _pick_keyboard(self, i):
        if 0 <= i < len(KEYBOARD_MODES):
            self.app.set_keyboard(KEYBOARD_MODES[i][0])

    def _pick_mic(self, i):
        if i == 0:
            self.app.set_mic(None, None)
        elif 1 <= i <= len(self.mics):
            self.app.set_mic(*self.mics[i - 1])

    def _set(self, attr, value):
        setattr(self.app, attr, value)
        self.save()

    def _autostart(self):
        v = self.w["autostart"]
        try:
            set_autostart(v.get())
        except OSError as e:
            self.overlay("error", e)
        v.set(autostart_enabled())

    def _open_dict(self):
        try:
            open_replacements(self.replacements)
        except OSError as e:
            self.overlay("error", e)

    def _open_page(self):
        info = self.upd.status()["info"] if self.upd else None
        if info:
            import webbrowser
            webbrowser.open(info["page"])

    @staticmethod
    def _update_text(s):
        info, err = s["info"], s["error"]
        try:
            t = time.localtime(s["checked"]) if s["checked"] else None
        except (OverflowError, OSError, ValueError):
            t = None
        when = f"{t.tm_mon}월 {t.tm_mday}일 {t.tm_hour}:{t.tm_min:02d}" if t else ""
        st = s["state"]
        if st == "checking":
            return "확인하는 중…"
        if st == "downloading":
            return f"{info['version']} 을 받는 중… {int(s['progress'] * 100)}%"
        if st == "installing":
            return f"{info['version']} 설치를 시작했습니다. soritype 이 잠깐 꺼졌다가 다시 켜집니다."
        if st == "available":
            return f"{info['version']} 이 나왔습니다." + (f"\n{err}" if err else "")
        if st == "latest":
            return "없습니다. 지금 버전이 최신입니다" + (f"({when} 확인)." if when else ".")
        if st == "error":
            return f"확인하지 못했습니다: {err}"
        return f"마지막 확인: {when}" if when else "아직 확인하지 않았습니다."

    def _build(self):
        import tkinter as tk
        from tkinter import ttk

        a = self.app
        win = self.win = tk.Toplevel(self.root)
        win.withdraw()
        win.title("soritype 설정")
        win.resizable(False, False)
        win.protocol("WM_DELETE_WINDOW", self.close)
        try:
            win.iconbitmap(str(HERE / "assets" / "icon.ico"))
        except tk.TclError:
            pass
        dpi = win.winfo_fpixels("1i") / 96

        def px(n):
            return round(n * dpi)
        fam = "Malgun Gothic"
        st = ttk.Style(win)
        st.configure(".", font=(fam, 10))  # tuples: a tkfont.Font is deleted from Tk once Python drops it
        st.configure("Note.TLabel", font=(fam, 9), foreground="#5c5c5c")
        st.configure("TNotebook.Tab", padding=(px(14), px(5)))
        win.option_add("*TCombobox*Listbox.font", (fam, 10))
        body = ttk.Frame(win, padding=(px(14), px(12), px(14), px(12)))
        body.pack(fill="both", expand=True)
        tabs = self.tabs = ttk.Notebook(body)
        tabs.pack(fill="both", expand=True)
        self.w, self.vals = {}, {}

        def section(title):
            f = ttk.Frame(tabs, padding=(px(14), px(14), px(14), px(4)))
            tabs.add(f, text=title)
            f.columnconfigure(0, minsize=px(150))  # the lists line up across tabs
            f.columnconfigure(1, weight=1)
            return f

        def note(f, row, text):
            ttk.Label(f, text=text, style="Note.TLabel", wraplength=px(self.WRAP), justify="left").grid(
                row=row, column=0, columnspan=3, sticky="w", pady=(px(2), px(8)))

        def combo(f, row, label, name, pick, button=None):
            ttk.Label(f, text=label).grid(row=row, column=0, sticky="w", padx=(0, px(12)))
            cb = ttk.Combobox(f, state="readonly", width=42)
            cb.grid(row=row, column=1, sticky="w")
            cb.bind("<<ComboboxSelected>>", lambda e: (self.picked.__setitem__(name, time.monotonic()),
                                                       pick(cb.current()), cb.selection_clear()))
            self.w[name] = cb
            if button:
                b = ttk.Button(f, text=button[0], command=button[1], width=20)
                b.grid(row=row, column=2, sticky="e", padx=(px(8), 0))
                self.w[name + "_btn"] = b

        def check(f, row, label, name, attr, text):
            v = self.w[name] = tk.BooleanVar(win, value=getattr(a, attr))
            ttk.Checkbutton(f, text=label, variable=v, command=lambda: self._set(attr, v.get())).grid(
                row=row, column=0, columnspan=3, sticky="w")
            note(f, row + 1, text)

        f = section("단축키")
        combo(f, 0, "길게 누르고 말하기", "hold", self._pick_hold, ("누르는 키로 지정…", lambda: a.capture_key("hold")))
        note(f, 1, "이 키를 누르고 있는 동안 듣고, 떼면 받아 적어 커서 자리에 넣습니다. "
                   "짧게 누르거나 다른 키와 함께 누르면 원래 키로 동작합니다.")
        combo(f, 2, "한 번 눌러 켜고 끄기", "toggle", self._pick_toggle,
              ("누르는 키로 지정…", lambda: a.capture_key("toggle")))
        note(f, 3, "한 번 누르면 듣기 시작하고, 다시 누르면 받아 적습니다. 길게 말할 때 편합니다. "
                   "Esc 를 누르면 받아 적지 않고 멈춥니다. 어느 방식이든 한 번에 2분까지 듣습니다.")
        combo(f, 4, "키보드 종류", "keyboard", self._pick_keyboard)
        note(f, 5, "한/영·한자 키를 단축키로 쓸 때만 상관있습니다. 한국어 키보드에는 이 두 키를 뗄 때 신호가 없는 "
                   "것이 있어 자동으로 알아냅니다. 떼도 받아쓰기가 끝나지 않거나 한/영 전환이 씹히면 직접 고르세요.")

        f = section("받아쓴 글")
        check(f, 0, "군말·반복 지우기", "clean", "clean",
              "\"어어\", \"음음\" 같은 군말과 \"그 그\"처럼 더듬은 말을 지웁니다.")
        check(f, 2, "끝에 띄어쓰기 붙이기", "space", "space",
              "받아 적은 글 끝에 빈칸을 하나 넣어, 이어서 받아쓴 글과 붙지 않게 합니다.")
        ttk.Label(f, text="넣는 방식").grid(row=4, column=0, sticky="w", padx=(0, px(12)))
        rf = ttk.Frame(f)
        rf.grid(row=4, column=1, columnspan=2, sticky="w")
        v = self.w["typing"] = tk.BooleanVar(win, value=a.typing)
        for val, text in ((False, "붙여넣기 (빠름)"), (True, "글자 입력 (클립보드 안 씀)")):
            ttk.Radiobutton(rf, text=text, variable=v, value=val,  # (v is rebound below: not in the lambda)
                            command=lambda: self._set("typing", self.w["typing"].get())).pack(
                side="left", padx=(0, px(16)))
        note(f, 5, "붙여넣기는 클립보드를 잠깐 빌려 쓰고 원래 내용을 되돌려 놓습니다. "
                   "붙여넣기가 잘 안 되는 프로그램에서는 글자 입력을 고르세요. 긴 글은 조금 느립니다.")
        ttk.Label(f, text="바꾸기 사전").grid(row=6, column=0, sticky="w", padx=(0, px(12)))
        ttk.Button(f, text="열기", command=self._open_dict).grid(row=6, column=1, sticky="w")
        note(f, 7, "자주 틀리는 말을 원하는 말로 고칩니다. 한 줄에 \"틀린 말 => 바꿀 말\"로 적고 저장하면 "
                   "바로 적용됩니다. 오른쪽을 비우면 그 말을 지웁니다.")

        f = section("마이크·시작")
        combo(f, 0, "사용할 마이크", "mic", self._pick_mic)
        note(f, 1, "바꾸면 다음 받아쓰기부터 그 마이크로 듣습니다. 새로 연결한 마이크는 soritype 을 다시 켜야 "
                   "목록에 나옵니다.")
        ttk.Separator(f).grid(row=2, column=0, columnspan=3, sticky="we", pady=(px(4), px(12)))
        v = self.w["autostart"] = tk.BooleanVar(win, value=autostart_enabled())
        ttk.Checkbutton(f, text="Windows 를 켜면 soritype 도 함께 켜기", variable=v, command=self._autostart).grid(
            row=3, column=0, columnspan=3, sticky="w")
        note(f, 4, "로그인하면 트레이에서 바로 받아쓰기를 기다립니다.")

        u = self.upd
        if u is not None:
            f = self.w["update"] = section("업데이트")
            v = self.w["upd_on"] = tk.BooleanVar(win, value=u.status()["enabled"])
            ttk.Checkbutton(f, text="새 버전이 나오면 알려 주기", variable=v,
                            command=lambda: u.set_enabled(self.w["upd_on"].get())).grid(
                row=0, column=0, columnspan=3, sticky="w")
            note(f, 1, "하루 한 번 GitHub 에 최신 버전 번호만 물어봅니다. 음성이나 받아쓴 글은 보내지 않습니다.")
            ttk.Separator(f).grid(row=2, column=0, columnspan=3, sticky="we", pady=(px(4), px(12)))
            ttk.Label(f, text="지금 버전").grid(row=3, column=0, sticky="w", padx=(0, px(12)))
            ttk.Label(f, text=__version__).grid(row=3, column=1, sticky="w")
            ttk.Label(f, text="새 버전").grid(row=4, column=0, sticky="nw", padx=(0, px(12)), pady=(px(6), 0))
            self.w["upd_status"] = ttk.Label(f, text="", wraplength=px(420), justify="left")
            self.w["upd_status"].grid(row=4, column=1, columnspan=2, sticky="w", pady=(px(6), 0))
            bf = ttk.Frame(f)
            bf.grid(row=5, column=1, columnspan=2, sticky="w", pady=(px(10), 0))
            for name, text, cmd in (("upd_check", "지금 확인", u.check_now), ("upd_install", "업데이트", u.install),
                                    ("upd_page", "바뀐 점 보기", self._open_page)):
                self.w[name] = ttk.Button(bf, text=text, command=cmd)
                self.w[name].pack(side="left", padx=(0, px(8)))
            note(f, 6, "업데이트를 누르면 설치 파일(약 4 MB)을 받아 GitHub 에 올라온 파일과 같은지 확인한 뒤 "
                       "설치합니다. soritype 이 잠깐 꺼졌다가 다시 켜지고, 설정·바꾸기 사전·음성 인식 모델은 "
                       "그대로입니다." if u.status()["installed"] else
                       "설치 프로그램으로 설치한 soritype 만 여기서 업데이트합니다. 저장소에서 받아 쓰고 있다면 "
                       "git pull 로 업데이트하세요.")

        foot = ttk.Frame(body)
        foot.pack(fill="x", pady=(px(10), 0))
        ttk.Label(foot, text=self.about, style="Note.TLabel").pack(side="left")
        ttk.Button(foot, text="닫기", command=self.close).pack(side="right")
        ttk.Label(foot, text="바꾼 설정은 바로 적용되고 저장됩니다.", style="Note.TLabel").pack(side="right", padx=px(12))

        self._sync(False)
        win.update_idletasks()
        ww, wh = win.winfo_reqwidth(), win.winfo_reqheight()
        win.geometry(f"+{max(0, (win.winfo_screenwidth() - ww) // 2)}+{max(0, (win.winfo_screenheight() - wh) // 3)}")
        if self.job is None:
            self.job = self.root.after(250, self._sync)

    def _sync(self, again=True):
        """Show what the app is set to now. again: the 250 ms timer (only one runs, while the window is open)."""
        if again:
            self.job = None
        win = self.win
        if win is None or not win.winfo_exists():
            return
        a = self.app
        for name, items in (("hold", self._hold_items), ("toggle", self._toggle_items),
                            ("keyboard", self._keyboard_items), ("mic", self._mic_items)):
            values, i = items()
            cb = self.w[name]
            if time.monotonic() - self.picked.get(name, -9.0) < 0.6:
                continue  # just picked: the app may not have applied it yet
            if self.vals.get(name) != values:
                self.vals[name] = values
                cb.configure(values=values)
            if cb.current() != i:
                cb.current(i)
        for name in ("hold", "toggle"):
            waiting = a.state == "capture" and a.capture_for == name
            self.w[name + "_btn"].configure(text="지금 키를 누르세요…" if waiting else "누르는 키로 지정…")
        for attr in ("clean", "space", "typing"):
            if self.w[attr].get() != getattr(a, attr):
                self.w[attr].set(getattr(a, attr))
        if self.upd is not None:
            s = self.upd.status()
            if self.w["upd_on"].get() != s["enabled"]:
                self.w["upd_on"].set(s["enabled"])
            text = self._update_text(s)
            if self.w["upd_status"].cget("text") != text:
                self.w["upd_status"].configure(text=text)
            busy = s["state"] in ("checking", "downloading", "installing")
            for name, on in (("upd_check", not busy), ("upd_install", s["state"] == "available" and s["installed"]),
                             ("upd_page", s["info"] is not None)):
                if self.w[name].instate(["disabled"]) == on:  # (instate gives a bool)
                    self.w[name].state(["!disabled" if on else "disabled"])
        if again:
            self.job = self.root.after(250, self._sync)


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
    """settings.json -> dict. A value that is missing or wrong is left out (its default applies), the rest kept."""
    try:
        with open(path, encoding="utf-8-sig") as f:  # tolerate a BOM (edited in Notepad)
            d = json.load(f)
    except (OSError, ValueError):
        return {}
    if not isinstance(d, dict):
        return {}
    out = {}
    def vks(xs):
        if not isinstance(xs, list):
            raise TypeError
        return tuple(int(k) for k in xs if 0 < int(k) < 256 and wi.hotkey_ok(int(k)))

    bad = (KeyError, TypeError, ValueError, OverflowError)
    try:
        keys = list(vks(d["keys"]))
        if keys:
            out["keys"] = keys
    except bad:
        pass
    try:  # [[vk, ...], ...]; [] = off
        if not isinstance(d["toggle"], list):
            raise TypeError
        out["toggle"] = tuple(g for g in map(vks, d["toggle"]) if g)
    except bad:
        pass
    for k in ("typing", "clean", "space"):
        if isinstance(d.get(k), bool):
            out[k] = d[k]
    if d.get("keyboard") in [m for m, _ in KEYBOARD_MODES]:
        out["keyboard"] = d["keyboard"]
    if isinstance(d.get("mic"), str) and d["mic"]:  # a name: device numbers change when one is added
        out["mic"] = d["mic"]
    if isinstance(d.get("update_check"), bool):
        out["update_check"] = d["update_check"]
    if type(d.get("update_checked")) in (int, float) and 0 <= d["update_checked"] < 4e9:  # (not NaN / inf)
        out["update_checked"] = float(d["update_checked"])
    if isinstance(d.get("update_notified"), str) and len(d["update_notified"]) < 32:
        out["update_notified"] = d["update_notified"]
    return out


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
    ap.add_argument("--settings", default=str(HERE / "settings.json"),
                    help="the settings window's choices are kept here")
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
        if wi.signal_event(SHOW_EVENT):  # started again (Start menu, shortcut): the running one shows its settings
            return
        msg = "soritype 받아쓰기가 이미 실행 중입니다.\n작업 표시줄 오른쪽의 트레이 아이콘(마이크)을 확인하세요."
        if sys.stderr is None:  # pythonw (Start menu / autostart): no console, so say it in a message box
            import ctypes
            ctypes.windll.user32.MessageBoxW(None, msg, "soritype 받아쓰기", 0x40 | 0x40000)  # info, topmost
        else:
            print(msg, file=sys.stderr)
        return
    show = wi.named_event(SHOW_EVENT)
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
    mics = input_devices()
    mic, mic_name = args.mic, None
    if args.mic is not None:
        mic_name = next((n for i, n in mics if i == args.mic), None)
    elif st.get("mic"):  # not connected now: the default one this time, and the choice is kept
        mic, mic_name = next((i for i, n in mics if n == st["mic"]), None), st["mic"]
    root = tk.Tk()
    overlay = Overlay(root)
    app = App(asr, Mic(mic), Cleaner(args.replacements), keys=keys, hold=args.hold, chord=chord,
              typing=args.type or st.get("typing", False), clean=not args.no_clean and st.get("clean", True),
              space=not args.no_space and st.get("space", True), log=args.log,
              verbose=args.verbose, ui=overlay, restore_after=args.restore_delay, trim_idle=gpu,
              keep_warm=gpu, keyboard=st.get("keyboard", "auto"))

    app.mic_name, app.mic_used = mic_name, mic_name if mic is not None else None
    save_lock = threading.Lock()  # the control, Tk and update threads all save
    upd = updater.Updater(__version__, HERE, enabled=st.get("update_check", True),
                          checked=st.get("update_checked", 0.0), notified=st.get("update_notified", ""))

    def save():
        with save_lock:  # (each value read inside: a save that waited here never writes an older one)
            u = upd.status()
            save_settings(args.settings, {"keys": sorted(app.keys), "toggle": [sorted(g) for g in app.chord],
                                          "typing": app.typing, "clean": app.clean, "space": app.space,
                                          "keyboard": app.kbd, "mic": app.mic_name, "update_check": u["enabled"],
                                          "update_checked": u["checked"], "update_notified": u["notified"]})
    app.on_change = save
    hook = wi.KeyHook(app.on_key, scan=True).start()
    overlay.on_settings = SettingsWindow(root, app, mics, args.replacements,
                                         f"soritype {__version__} · 음성 인식: {device_name}", save, overlay, upd).show
    icon, overlay.tray_set = tray_icon(app, overlay, args.replacements, device_name, upd)

    def upd_changed():  # only the update values: a check must not save --no-clean and such for good
        with save_lock:
            u = upd.status()
            try:
                with open(args.settings, encoding="utf-8-sig") as f:
                    d = json.load(f)
            except (OSError, ValueError):
                d = {}
            d = d if isinstance(d, dict) else {}
            d.update(update_check=u["enabled"], update_checked=u["checked"], update_notified=u["notified"])
            save_settings(args.settings, d)
        overlay("update", None)  # (no such state: only the tray follows, its menu gets the new-version item)
    upd.on_change = upd_changed
    upd.notify = getattr(icon, "soritype_notify", None)
    upd.quit_app = lambda: overlay("quit", None)  # the installer started: it starts soritype again when done
    upd.start()

    def wait_show():
        while wi.wait_event(show):
            overlay("settings", None)
    if show:
        threading.Thread(target=wait_show, daemon=True, name="show").start()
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
