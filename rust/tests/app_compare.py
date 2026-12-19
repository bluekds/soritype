"""Interactive whole-app benchmark. Invoke through scripts/run.sh on an isolated desktop."""
import argparse
from contextlib import contextmanager, ExitStack
import ctypes as C
from ctypes import wintypes as W
import hashlib
import json
import os
from pathlib import Path
from queue import Queue, Empty
import subprocess as sp
import sys
import threading
import time
from time import perf_counter as clock

TEST = Path(__file__).resolve().parent
APP = TEST.parents[1]
WORK = APP.parents[1]
CACHE = WORK/".cache"
OUT = CACHE/"tmp/app-compare"
EXE = CACHE/"tmp/soritype-target/release/soritype.exe"
# Point at a separate v1.5.0 checkout for the Python baseline.
sys.path.insert(0, os.environ["SORITYPE_PYTHON_BASELINE"])
U = C.windll.user32
U.CreateWindowExW.restype = W.HWND
U.CreateWindowExW.argtypes = [W.DWORD, W.LPCWSTR, W.LPCWSTR, W.DWORD, C.c_int, C.c_int,
                               C.c_int, C.c_int, W.HWND, W.HMENU, W.HINSTANCE, C.c_void_p]
U.GetForegroundWindow.restype = W.HWND
U.GetFocus.restype = W.HWND
U.SetFocus.argtypes = [W.HWND]
U.SetForegroundWindow.argtypes = [W.HWND]
U.SetWindowTextW.argtypes = [W.HWND, W.LPCWSTR]
U.GetWindowTextLengthW.argtypes = [W.HWND]
U.DestroyWindow.argtypes = [W.HWND]


def need(value, message):
    if not value:
        raise RuntimeError(message)


def pump():
    msg = W.MSG()
    while U.PeekMessageW(C.byref(msg), None, 0, 0, 1):
        U.TranslateMessage(C.byref(msg))
        U.DispatchMessageW(C.byref(msg))


def wait(test, timeout):
    end = clock()+timeout
    while True:
        pump()
        if test():
            return clock()
        need(clock() < end, "test timed out")
        time.sleep(.002)


def key(up):
    k = wi._key(0x86, flags=wi.KEYEVENTF_KEYUP if up else 0)
    k.u.ki.dwExtraInfo = 0
    wi._send([k])


@contextmanager
def session():
    original=json.loads(sp.check_output(["powershell","-NoProfile","-ExecutionPolicy",
        "Bypass","-File",TEST/"app_session.ps1","-Json"]).decode("utf-8-sig"))
    kernel=C.WinDLL("kernel32",use_last_error=True)
    kernel.OpenMutexW.restype=W.HANDLE
    kernel.OpenMutexW.argtypes=[W.DWORD,W.BOOL,W.LPCWSTR]
    kernel.CloseHandle.argtypes=[W.HANDLE]
    def free():
        lock=kernel.OpenMutexW(0x100000,False,r"Local\voice_asr_dictate")
        if lock:
            kernel.CloseHandle(lock)
            return False
        return C.get_last_error()==2
    try:
        if original["pid"]:
            input("Exit Python from the tray, then press Enter: ")
        need(free(),"existing app still running")
        yield
    finally:
        if free():
            launcher=original["launcher"]
            if launcher:
                sp.Popen([os.environ["COMSPEC"],"/d","/c",launcher],cwd=Path(launcher).parent,creationflags=sp.CREATE_NO_WINDOW)
            else:
                sp.Popen(original["command"],executable=original["exe"],cwd=APP)
        else:
            print("Mutex already occupied. Verify Python is running.",flush=True)


def finish(child):
    try:
        need(child.wait(20)==0,"child failed")
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()


def save(path, obj):
    tmp=path.with_suffix(".writing")
    tmp.write_text(json.dumps(obj),encoding="utf8")
    tmp.replace(path)


def bench(kind, dev, n, mode, folder, target, pcm, args):
    folder.mkdir(parents=True)
    settings = folder/"settings.json"
    settings.write_text('{"update_check":false}', encoding="utf8")
    repl = folder/"replacements.txt"
    repl.write_bytes(b"")
    env = dict(os.environ, SORITYPE_BENCH=str(folder), CUDA_CACHE_DISABLE="1",
               PYTHONDONTWRITEBYTECODE="1")
    for flag, enabled in [("SORITYPE_SHORT", args.short), ("SORITYPE_NO_WARM", mode=="off")]:
        env.pop(flag, None)
        if enabled:
            env[flag] = "1"
    opts = ["--settings",settings,"--replacements",repl,"--device",dev,
            "--threads","8","--key","86","--toggle","off"]
    cmd = [sys.executable, TEST/"app_python.py"] if kind=="python" else [
        EXE,"--fake-mic","--runtime",CACHE/"soritype-runtime"/dev,"--models",APP/"models"]
    rows=[]
    marks, events = Queue(), []

    def reader():
        for raw in proc.stdout:
            if raw.startswith(b"@ "):
                _, tag, stamp, *more = raw.decode("ascii").split()
                marks.put((tag, float(stamp), more))



    def mark(name, timeout=15):
        found = []
        def poll():
            need(proc.poll() is None, "child exited before "+name)
            while True:
                try:
                    entry = marks.get_nowait()
                except Empty:
                    return False
                events.append(entry)
                if entry[0] == name:
                    found.append(entry)
                    return True
        wait(poll, timeout)
        return found[0]

    def pause(seconds):
        until = clock()+seconds
        wait(lambda: clock() >= until, seconds+2)

    def speak(seconds, label):
        clip = (pcm*7)[:round(seconds*16000)*4]
        (folder/"clip.pcm").write_bytes(clip)
        need(U.GetForegroundWindow()==target and U.GetFocus()==target, "Edit lost focus")
        need(not wi.modifiers_down(), "modifier down")
        U.SetWindowTextW(target, "")
        down = clock()
        key(False)
        try:
            _, first, size = mark("first")
            need(int(size[0])*4 == len(clip), "wrong PCM")
            pause(seconds)
            need(U.GetForegroundWindow()==target and U.GetFocus()==target,"focus changed")
        finally:
            up = clock()
            key(True)
        try:
            shown = wait(lambda: U.GetWindowTextLengthW(target)>0, 10)
        except RuntimeError:
            # Keep what the app reported when the text never reaches the Edit.
            fg = U.GetForegroundWindow()
            name = C.create_unicode_buffer(256)
            U.GetClassNameW(fg, name, 256)
            state = dict(foreground=fg==target, focus=U.GetFocus()==target, window_class=name.value,
                         length=U.GetWindowTextLengthW(target), down=down, up=up)
            try:
                mark("result", 15)
            except RuntimeError as late:
                state["late"] = str(late)
            state["length_after"] = U.GetWindowTextLengthW(target)
            state["marks"] = [e for e in events if e[1] >= down and e[0] != "warm"]
            state["warm"] = [e for e in events if e[1] >= down and e[0] == "warm"][-5:]
            save(folder/"diag.json", state)
            raise
        _, done, data = mark("result")
        need(data[0]=="pasted", "unexpected output "+data[0])
        decode = {k:t for k,t,_ in events if up<=t<=done and k in ("asr","decoded")}
        warm = [(t,float(v[0])) for k,t,v in events if k=="warm" and down<=t<=up]
        need("asr" in decode and "decoded" in decode and decode["asr"]<=decode["decoded"],"missing ASR marker")
        rows.append(dict(label=label,down=down,first=first,up=up,edit=shown,done=done,
                    sent_latency=float(data[1]),warm=warm,**decode))
        save(folder/"partial.json",dict(start=start,ready=ready,rows=rows,marks=events))

    with ExitStack() as cleanup:
        err=cleanup.enter_context((folder/"stderr.log").open("wb"))
        start=clock()
        proc=sp.Popen(cmd+opts,env=env,stdout=sp.PIPE,stderr=err)
        cleanup.callback(finish,proc)
        threading.Thread(target=reader,daemon=True).start()
        sampler = sp.Popen(["powershell","-NoProfile","-ExecutionPolicy","Bypass","-File",
                            TEST/"app_sample.ps1",str(proc.pid),folder,dev],
                           creationflags=sp.CREATE_NO_WINDOW)
        cleanup.callback(finish,sampler)
        cleanup.callback((folder/"stop").touch)
        _, ready, value = mark("ready",90)
        need(value==[dev], "wrong EP")
        wait(lambda:(folder/"sampling").exists(),10)
        wi.tap_key(0x87)  # F24 releases Windows foreground lock
        U.SetForegroundWindow(target)
        U.SetFocus(target)
        pause(10)
        for _ in range(args.clips):
            speak(5,"five")
            pause(1.1)
        if mode=="on":
            for s in (3.2,7.5,12.1,5.4,9.8):
                speak(s,"session")
            speak(31,"long")
            pause(2.5)
        last = rows[-1]["up"]
        trim = last+(5 if args.short else 60)
        if mode=="on":
            if dev=="cuda":
                _, trim, _ = mark("trim",75)
            else:
                pause(trim-clock())
            pause(11)
            for s in (6.3,12.1):
                speak(s,"resume")
        info = dict(kind=kind,device=dev,round=n,mode=mode,start=start,ready=ready,ac=wi.on_ac_power(),
                    pid=proc.pid,rows=rows,marks=events,trim=trim,short=args.short,
                    pcm_sha256=hashlib.sha256(pcm).hexdigest(),cores=os.cpu_count(),threads=8,ort=args.ort,driver=args.driver)
        need(info["ac"],"AC disconnected")
    from app_table import summarize
    # Validation belongs to the trial, before it is eligible for resume skipping.
    summarize(folder,info)
    save(folder/"trial.json",info)


if __name__=="__main__":
    ap=argparse.ArgumentParser()
    ap.add_argument("--interactive",action="store_true")
    ap.add_argument("--short",action="store_true")
    ap.add_argument("--rounds",type=int,default=5)
    ap.add_argument("--clips",type=int,default=20)
    ap.add_argument("--resume",type=Path)
    args=ap.parse_args()
    need(args.clips>0 and args.rounds>0,"positive counts required")
    need(args.interactive and os.getenv("SORITYPE_INTERACTIVE")=="YES","interactive opt-in required")
    import win_input as wi
    need(wi.on_ac_power(),"AC power required")
    import importlib.metadata
    args.ort=importlib.metadata.version("onnxruntime-gpu")
    try:
        args.driver=sp.check_output(["nvidia-smi","--query-gpu=driver_version","--format=csv,noheader"],timeout=10,text=True).strip()
    except (OSError,sp.SubprocessError):
        args.driver=None
    with session():
        pcm=(CACHE/"tmp/parity/0.pcm").read_bytes()[:320000]
        need(len(pcm)==320000,"public fixture missing")
        saved=wi.clipboard_save()
        need(saved is not None,"unsupported clipboard, no change")
        target=U.CreateWindowExW(0,"EDIT","",0x10cf0080,100,100,750,180,None,None,None,None)
        need(target,"Edit creation failed")
        try:
            run=args.resume or OUT/time.strftime("%Y%m%d-%H%M%S")
            need(run.resolve().parent==OUT.resolve(),"invalid resume folder")
            run.mkdir(parents=True,exist_ok=True)
            spec=dict(protocol=2,short=args.short,clips=args.clips,rounds=args.rounds,ort=args.ort,
                      driver=args.driver,pcm=hashlib.sha256(pcm).hexdigest())
            if args.resume:
                need(json.loads((run/"spec.json").read_text())==spec,"resume configuration mismatch")
            else:
                save(run/"spec.json",spec)
            failed=0
            for dev in ("cpu","cuda"):
                for n in range(args.rounds):
                    order=["python","rust"][::(-1 if n%2 else 1)]
                    for mode in (["on","off"] if dev=="cuda" else ["on"]):
                        for kind in order:
                            folder=run/f"{dev}-{kind}-{mode}-{n}"
                            if (folder/"trial.json").exists():
                                continue
                            if folder.exists():
                                folder.rename(run/(folder.name+".failed-"+str(time.time_ns())))
                            print(folder.name,flush=True)
                            try:
                                bench(kind,dev,n,mode,folder,target,pcm,args)
                            except Exception as error:
                                failed+=1
                                print("Failed:",error,flush=True)
                                folder.mkdir(exist_ok=True)
                                save(folder/"failed.json",dict(error=str(error)))
            print("Done",run,"failed",failed,flush=True)
        finally:
            U.DestroyWindow(target)
            wi.clipboard_restore(saved)
