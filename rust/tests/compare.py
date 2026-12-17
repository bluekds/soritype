"""Compare complete reports without reading any corpus outside the prepared fixtures."""
import json
import sys
import unicodedata
from pathlib import Path

OUT = Path(__file__).resolve().parents[4] / ".cache/tmp/parity"

def read(name):
    return json.loads((OUT / name).read_text(encoding="utf8"))

def rows(name):
    data = [json.loads(s) for s in (OUT/name).read_text(encoding="utf8").splitlines()]
    assert len(data) == 302
    return data

def normalize(s):
    return "".join(c for c in unicodedata.normalize("NFKC", s).lower()
                   if not c.isspace() and unicodedata.category(c)[0] not in "PSC")

def distance(a,b):
    prev = list(range(len(b)+1))
    for i,x in enumerate(a,1):
        cur = [i]
        for j,y in enumerate(b,1):
            cur.append(min(cur[-1]+1,prev[j]+1,prev[j-1]+(x!=y)))
        prev = cur
    return prev[-1]

def cer(items,field):
    e = n = 0
    for r in items[:300]:
        ref = normalize(r["ref"])
        e += distance(ref,normalize(r[field]))
        n += len(ref)
    return 100*e/n

def compare(label):
    ep = "cuda" if label=="full" else label
    py = rows(ep+".jsonl")
    rs = rows("rust-"+label+".jsonl")
    pbench = read(ep+"-bench.json")
    rbench = read("rust-"+label+"-bench.json")
    assert len(pbench["ms"]) == len(rbench["ms"]) == 20
    for p,r in zip(py,rs):
        assert p["id"] == r["id"]
        p["rust"] = r["text"]
    def count(func,limit=302):
        return sum(func(p,r) for p,r in zip(py[:limit],rs[:limit]))
    def regions(p,r,key):
        return p["regions"]==r[key] and p["samples"]==r["samples" if key=="regions" else "same_samples"]
    py_cer,rs_cer = cer(py,"text"),cer(py,"rust")
    s = dict(python_ms=pbench["median"],rust_ms=rbench["median"],ratio=rbench["median"]/pbench["median"],
             fir=rbench["fir"],python_cer=py_cer,rust_cer=rs_cer,delta_pp=rs_cer-py_cer,
             injected=count(lambda p,r:p["ids"]==r["injected"],300),
             detok=count(lambda p,r:p["text"]==r["injected_text"]),
             native=count(lambda p,r:p["ids"]==r["native"],300),
             split=count(lambda p,r:p["lens"]==r["lens"]),
             same_regions=count(lambda p,r:regions(p,r,"same")),
             actual_regions=count(lambda p,r:regions(p,r,"regions")),
             **{key:max(r[key] for r in rs) for key in ("rmse","max","vad")})
    s["long"] = [dict(seconds=p["id"],samples=p["lens"],injected=p["ids"]==r["injected"],
                      native=p["ids"]==r["native"],text=p["text"]==r["text"])
                 for p,r in zip(py[300:],rs[300:])]
    s["investigate"] = s["native"] < (270 if ep=="cpu" else 295)
    s["pass"] = (s["ratio"]<=1.1 and s["injected"]==300 and abs(s["delta_pp"])<=.15
                 and s["rmse"]<=1e-5 and s["max"]<=1e-3 and s["vad"]<=1e-5 and s["fir"]<=2e-6
                 and s["detok"]==s["split"]==s["same_regions"]==s["actual_regions"]==302 and all(x["injected"] for x in s["long"]))
    return s

if __name__ == "__main__":
    if len(sys.argv)>1:
        print(json.dumps(compare(sys.argv[1]),indent=2))
        raise SystemExit(0)
    result = {label:compare(label) for label in ("cpu","cuda","full")}
    paired = zip(rows("rust-cuda.jsonl"), rows("rust-full.jsonl"))
    result["cuda_full_equal"] = sum(a==b for a,b in paired)
    summary = json.dumps(result,indent=2)
    print(summary)
    (OUT/"summary.json").write_text(summary,encoding="utf8")
    if result["cuda_full_equal"]!=302 or not all(result[k]["pass"] for k in ("cpu","cuda","full")):
        raise SystemExit(1)
