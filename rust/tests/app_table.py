"""Generate a paired summary from app_compare.py output. Never probes running apps."""
from statistics import median
import argparse
import ctypes as C
import json
from pathlib import Path


def mid(xs):
    have = [v for v in xs if v is not None]
    return median(have) if have else None


def summarize(folder,d=None):
    d = d or json.loads((folder/"trial.json").read_text())
    samples = json.loads((folder/"samples.json").read_text(encoding="utf-8-sig"))
    utter = [r for r in d["rows"] if r["label"]=="five"]
    assert utter and samples and all(r["decoded"] >= r["asr"] for r in utter)
    import math
    out = {"준비 ms":1000*(d["ready"]-d["start"])}
    for name, values in [
        ("해제→추론 시작",[r["asr"]-r["up"] for r in utter]),
        ("첫 샘플", [r["first"]-r["down"] for r in utter]),
        ("추론",[r["decoded"]-r["asr"] for r in utter]),
        ("해제→전송",[r["sent_latency"] for r in utter]),
        ("해제→Edit",[r["edit"]-r["up"] for r in utter]),
        ("재개 해제→Edit",[r["edit"]-r["up"] for r in d["rows"] if r["label"]=="resume"]),
        ("keep_warm 소요",[t for r in utter for _,t in r["warm"]]),
        ("keep_warm 주기",[b[0]-a[0] for r in utter for a,b in zip(r["warm"],r["warm"][1:])])]:
        value = mid(values)
        out[name+" ms"] = None if value is None else 1000*value
    out["해제→Edit p90 ms"] = 1000*sorted(r["edit"]-r["up"] for r in utter)[math.ceil(.9*len(utter))-1]
    tails=[]
    for r in utter:
        a,b=[min(samples,key=lambda s:abs(s["t"]-r["decoded"]-dt)) for dt in (0,1)]
        if abs(b["t"]-a["t"]-1)<.2:
            tails.append(b["cpu"]-a["cpu"])
    out["추론 후 1초 core-s"] = mid(tails)
    out["keep_warm 횟수"] = mid(len(r["warm"]) for r in utter)
    out["스레드 수"] = mid(s.get("threads") for s in samples)
    out["전체 CPU 초"] = samples[-1]["cpu"]
    out["최대 WS MiB"] = samples[-1]["peak"]/2**20
    out["표본 간격 ms"] = 1000*mid(b["t"]-a["t"] for a,b in zip(samples,samples[1:]))
    phases = {"준비 후":[(d["ready"],utter[0]["down"])],
              "녹음 최대":[(r["down"],r["up"]) for r in d["rows"]],
              "추론·출력 최대":[(r["up"],r["done"]) for r in d["rows"]]}
    long=[(r["done"]+.3,r["done"]+2.3) for r in d["rows"] if r["label"]=="long"]
    if long:
        phases["장문 직후"]=long
    if d["mode"]=="on":
        phases["정리 전"]=[(d["trim"]-(4 if d["short"] else 10),d["trim"])]
        phases["정리 후"]=[(d["trim"]+1,d["trim"]+11)]
    for phase, windows in phases.items():
        rows=[s for s in samples if any(a<=s["t"]<b for a,b in windows)]
        assert len(rows)>=2, (folder,phase)
        if "최대" not in phase:
            a,b=rows[0],rows[-1]
            out[phase+" CPU %"]=100*(b["cpu"]-a["cpu"])/(b["t"]-a["t"])/d["cores"]
        for key in ("private","ws","commit","gpu"):
            values=[r[key]/2**20 for r in rows if r[key] is not None]
            out[f"{phase} {key} MiB"]=(max(values) if "최대" in phase else median(values)) if values else None
    return d,out


def disk(path):
    # Count NTFS hard links just once. Avoid junctions and symlinks.
    import msvcrt
    info=C.windll.kernel32.GetFileInformationByHandleEx
    info.argtypes=[C.c_void_p,C.c_int,C.c_void_p,C.c_uint32]
    info.restype=C.c_int
    seen=set()
    total=physical=0
    for root,dirs,files in path.walk():
        dirs[:]=[n for n in dirs if not (root/n).is_junction() and not (root/n).is_symlink()]
        for name in files:
            p=root/name
            if p.is_symlink():
                continue
            st=p.stat()
            total+=st.st_size
            fid=(st.st_dev,st.st_ino)
            if fid not in seen:
                seen.add(fid)
                # FILE_STANDARD_INFO starts with LARGE_INTEGER AllocationSize.
                data=(C.c_int64*3)()
                with p.open("rb") as handle:
                    if not info(msvcrt.get_osfhandle(handle.fileno()),1,C.byref(data),C.sizeof(data)):
                        raise C.WinError()
                physical+=data[0]
    return total,physical


def main():
    p=argparse.ArgumentParser()
    p.add_argument("run",type=Path)
    p.add_argument("--packages",type=Path,help="Only staged python/ and rust/ trees")
    args=p.parse_args()
    lines=["# 앱 비교","", "각 실행의 중앙값을 다시 집계합니다. GPU 사용량을 읽을 수 없으면 — 로 표시합니다."]
    pair={}
    fixtures=set()
    for item in args.run.glob("*/trial.json"):
        try:
            d,row=summarize(item.parent)
        except (KeyError,ValueError,AssertionError,OSError) as error:
            lines.append(f"집계 제외 {item.parent.name} ({error})")
            continue
        fixtures.add((d["pcm_sha256"],d["short"],d["threads"],d.get("ort"),d.get("driver")))
        pair.setdefault((d["device"],d["mode"]),{}).setdefault(d["round"],{})[d["kind"]]=row
    if len(fixtures)>1:
        raise ValueError("mixed fixtures or runtime")
    short=not fixtures or next(iter(fixtures))[1]
    lines.append("단축 검증 또는 결과 없음" if short else "실제 60초")
    for device,mode in [("cpu","on"),("cuda","on"),("cuda","off")]:
        rounds=pair.get((device,mode),{})
        complete={n:r for n,r in rounds.items() if "python" in r and "rust" in r}
        lines.extend(["",f"## {device} · keep_warm {mode} · 짝 {len(complete)}회"])
        if not complete:
            lines.append("집계 가능한 짝 없음")
            continue
        py,rs=[[r[k] for r in complete.values()] for k in ("python","rust")]
        grade=not short and len(complete)>=5
        if not grade:
            lines.append("단축 또는 표본 부족으로 판정 보류")
        lines.extend(["| 항목 | Python | Rust | 비율 % (CPU는 차이 %p) | 판정 |","|---|---:|---:|---:|---|"])
        fmt=lambda n:"—" if n is None else f"{n:.3f}"
        result={}
        for key in py[0]:
            a,b=[mid(r[key] for r in records) for records in (py,rs)]
            result[key]=b
            cpu=key.endswith("CPU %")
            ratio=None if not a or b is None else 100*b/a
            delta=b-a if cpu else ratio
            status="—"
            if grade and mode=="on" and (cpu or key in ("준비 ms","추론 ms","해제→Edit ms","정리 후 private MiB")):
                status="통과" if delta is not None and delta<=(.5 if cpu else 110) else "검토"
            lines.append(f"| {key} | {fmt(a)} | {fmt(b)} | {fmt(delta)} | {status} |")
        if grade and device=="cuda" and mode=="on":
            lines.append("GPU 정리 후 private WS 감소 " + ("통과" if result["정리 후 private MiB"]<result["정리 전 private MiB"] else "검토"))
        if grade and mode=="off":
            on=pair.get(("cuda","on"),{})
            common=[n for n in complete if len(on.get(n,{}))==2]
            if len(common)>=5:
                warm,cold=[median(group[n]["rust"]["해제→Edit ms"] for n in common) for group in (on,complete)]
                lines.append("GPU keep_warm 지연 " + ("통과" if warm<=cold else "검토"))
    lines.extend(["", "실패한 시도 " + str(len(list(args.run.glob("*/failed.json")))) + "개"])
    if args.packages:
        lines.extend(["","| 패키지 | 논리 바이트 | 할당 바이트 |","|---|---:|---:|"])
        for kind in ("python","rust"):
            path=args.packages/kind
            assert path.is_dir()
            a,b=disk(path)
            lines.append(f"| {kind} | {a} | {b} |")
        for artifact in args.packages.glob("*.exe"):
            lines.append(f"| {artifact.name} | {artifact.stat().st_size} | — |")
    (args.run/"comparison.md").write_text("\n".join(lines)+"\n",encoding="utf8")


if __name__=="__main__":
    main()
