"""Check the evaluation labels by ear before training: a page on this PC, nothing is uploaded.

  .\\run.cmd review_eval.py [--no-browser]

The evaluation segments are what every result is measured on, so their labels must be exactly right.
For each segment the page plays the audio and shows the label (editable) and what the original model wrote.
Rows where the two differ are marked: there either the model or the label is wrong.
Edits are saved to work/my/eval_labels.json as you type (labels, segments to leave out of the evaluation).
A saved label stays tied to its segment's time, subtitle text and audio: if prep_data.py later changes any of
them, that segment comes back unreviewed. The page is served at http://127.0.0.1:<port> by this script only
while it runs, and only with the random key in its address; Ctrl+C ends it.
"""
import html
import json
import re
import secrets
import shutil
import sys
import threading
import webbrowser
from datetime import datetime
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, quote, unquote, urlsplit

import soundfile as sf

from common import MY, Recordings, SR, cer_counts, need, read_jsonl, reviewed, segment_key, write_jsonl

NO_BROWSER = "--no-browser" in sys.argv  # just serve the page (open the printed address yourself)
OUT = MY / "review"
SAVED = MY / "eval_labels.json"

need(MY / "segments.jsonl", ".\\run.cmd prep_data.py 를 실행하세요.")
rows = [r for r in read_jsonl(MY / "segments.jsonl") if r["split"] == "eval"]
segs = [segment_key(r) for r in rows]
saved = json.loads(SAVED.read_text(encoding="utf-8")) if SAVED.exists() else {}
ok, stale = reviewed(rows, saved)
if stale:
    old = SAVED.with_name("eval_labels.old.json")
    shutil.copy(SAVED, old)
    print(f"주의: 검수한 라벨 {stale}개는 그 뒤 자막·녹음이 바뀌어 다시 확인해야 합니다(전의 파일: {old.name}).")

sig = json.dumps(segs, ensure_ascii=False)
sig_file = OUT / "segments_sig.json"
if OUT.exists() and (not sig_file.exists() or sig_file.read_text(encoding="utf-8") != sig):
    shutil.rmtree(OUT)  # prep_data.py was run again: clips and model output belong to the old segments
(OUT / "clips").mkdir(parents=True, exist_ok=True)
(OUT / "segments_sig.json").write_text(sig, encoding="utf-8")
recs = Recordings()
for r in rows:
    clip = OUT / "clips" / f"{r['id']}.wav"
    if not clip.exists():
        sf.write(clip, recs.cut(r["rec"], r["start"], r["end"]), SR, subtype="PCM_16")

hyp_file = OUT / "hyp_base.jsonl"
hyp = {h["id"]: h["hyp"] for h in read_jsonl(hyp_file)} if hyp_file.exists() else {}
todo = [r for r in rows if r["id"] not in hyp]
if todo:
    from common import load_model, transcribe

    print(f"원본 모델로 평가 구간 {len(todo)}개 받아쓰는 중...", flush=True)
    processor, model = load_model()
    audios = [recs.cut(r["rec"], r["start"], r["end"]) for r in todo]
    for r, h in zip(todo, transcribe(processor, model, audios, batch_size=1)):  # one at a time, as the app decodes
        hyp[r["id"]] = h
    write_jsonl(hyp_file, [{"id": k, "hyp": v} for k, v in hyp.items()])
    del model

labels = {r["id"]: saved.get("labels", {}).get(r["id"], r["text"]) if r["id"] in ok else r["text"] for r in rows}
excluded = set(saved.get("exclude", [])) & ok
done = {k for k, v in saved.get("done", {}).items() if v} & ok
state = {"labels": labels, "done": {r["id"]: r["id"] in done for r in rows}, "exclude": sorted(excluded)}
KEY = secrets.token_urlsafe(16)  # needed for every request: the page, its clips, /state and /save
lock = threading.Lock()
seen = {}  # (page, segment) -> newest version saved: a late request from the same page never undoes a newer one


def ts(s):
    return f"{int(s // 60):02d}:{s % 60:04.1f}"


cards, n_diff = [], 0
for i, r in enumerate(rows):
    e, n = cer_counts(labels[r["id"]], hyp[r["id"]])
    n_diff += e > 0
    diff = f'<span class="badge diff">모델과 {e}자 다름</span>' if e else '<span class="badge same">모델과 같음</span>'
    cards.append(f"""
<section class="seg{' isdone' if r['id'] in done else ''}" data-id="{r['id']}" data-hyp="{html.escape(hyp[r['id']])}">
  <div class="head"><span class="n">{i + 1}/{len(rows)}</span> <b>{html.escape(r['rec'])}</b> {ts(r['start'])}–{ts(r['end'])} {diff}
    <label><input type="checkbox" class="excl" disabled{' checked' if r['id'] in excluded else ''}> 평가에서 빼기</label>
    <label class="ok"><input type="checkbox" class="done" disabled{' checked' if r['id'] in done else ''}> 확인함</label></div>
  <audio controls preload="none" src="clips/{quote(r['id'])}.wav?k={KEY}"></audio>
  <textarea rows="2" disabled>{html.escape(labels[r['id']])}</textarea>
  <div class="ref"><span>원본 모델</span> {html.escape(hyp[r['id']])}</div>
</section>""")

minutes = sum(r["end"] - r["start"] for r in rows) / 60
page = f"""<!DOCTYPE html>
<html lang="ko"><head><meta charset="utf-8"><title>평가 라벨 확인 ({len(rows)}구간)</title>
<style>
body{{font-family:'Malgun Gothic',system-ui,sans-serif;max-width:960px;margin:0 auto;padding:16px 20px 80px;background:#fafaf8;color:#222}}
h1{{font-size:20px;margin:8px 0}} .guide{{background:#fff;border:1px solid #ddd;border-radius:8px;padding:10px 14px;font-size:14px;line-height:1.6}}
.seg{{background:#fff;border:1px solid #ddd;border-radius:8px;padding:10px 14px;margin:12px 0}}
.seg.isdone{{border-color:#6a9;background:#f4fbf7}} .seg.isexcl{{opacity:.55}}
.head{{font-size:14px;color:#555;display:flex;gap:12px;align-items:center;flex-wrap:wrap}} .n{{color:#999}} .ok{{margin-left:auto}}
.diff{{color:#a50;font-weight:bold}} .same{{color:#999}} label{{cursor:pointer}}
audio{{width:100%;margin:6px 0;height:36px}}
textarea{{width:100%;box-sizing:border-box;font-size:16px;line-height:1.5;padding:6px 8px;border:1px solid #bbb;border-radius:6px;font-family:inherit}}
textarea.edited{{border-color:#c80;background:#fffaf0}}
.ref{{font-size:14px;color:#666;margin-top:4px}} .ref span{{display:inline-block;width:70px;color:#999}}
.bar{{position:fixed;bottom:0;left:0;right:0;background:#222;color:#fff;padding:10px 20px;font-size:14px}}
</style></head><body>
<h1>평가 라벨 확인 — {len(rows)}구간, 약 {minutes:.0f}분 (모델과 다른 곳 <span id="ndiff">{n_diff}</span>구간)</h1>
<div class="guide">
들으면서 입력칸이 <b>말한 그대로</b>가 되게 고쳐 주세요. "어", "음", 되풀이한 말도 들리는 대로 적습니다.<br>
용어 표기(예: Agent / 에이전트, 100 / 백)는 학습 자막과 같은 방식으로 맞춥니다. 띄어쓰기·문장부호는 점수에 들어가지 않습니다.<br>
"모델과 다름" 표시가 있는 구간부터 보면 빠릅니다. 다른 사람 목소리가 섞였거나 알아들을 수 없으면 "평가에서 빼기".<br>
고치는 대로 <code>{html.escape(str(SAVED))}</code> 에 저장됩니다. 아래 막대에 "저장됨"이 나온 뒤 이 창을 닫고 명령 창에서 Ctrl+C.
</div>
{''.join(cards)}
<div class="bar" id="stat"></div>
<script>
const KEY=new URLSearchParams(location.search).get('k')||'';
const segs=[...document.querySelectorAll('.seg')], byId={{}}, orig={{}};
segs.forEach(s=>{{byId[s.dataset.id]=s; orig[s.dataset.id]=s.querySelector('textarea').defaultValue;}});
// same scoring as common.py: NFKC, lower case, punctuation/symbols/spaces removed, character edit distance
function norm(t){{return [...t.normalize('NFKC').toLowerCase().replace(/[\\p{{P}}\\p{{S}}\\p{{C}}\\s]/gu,'')];}}
function dist(a,b){{let p=[...Array(b.length+1).keys()];for(let i=1;i<=a.length;i++){{const c=[i];
  for(let j=1;j<=b.length;j++)c.push(Math.min(p[j]+1,c[j-1]+1,p[j-1]+(a[i-1]!==b[j-1])));p=c;}}return p[b.length];}}
const VAL={{label:s=>s.querySelector('textarea').value.trim(),done:s=>s.querySelector('.done').checked,
  exclude:s=>s.querySelector('.excl').checked}};
const PAGE=Math.random().toString(36).slice(2)+Date.now().toString(36);  // the server ignores this page's older requests
let timer=null,msg='불러오는 중...',chain=Promise.resolve();
const ver={{}},dirty=new Map();  // segment -> fields changed since their last successful save
function show(){{let e=0,k=0,x=0,d=0;segs.forEach(s=>{{const id=s.dataset.id,t=s.querySelector('textarea');
  const ed=t.value.trim()!==orig[id].trim();t.classList.toggle('edited',ed);e+=ed;
  const n=dist(norm(t.value),norm(s.dataset.hyp)),bd=s.querySelector('.badge');d+=n>0;
  bd.className='badge '+(n?'diff':'same');bd.textContent=n?`모델과 ${{n}}자 다름`:'모델과 같음';
  const dn=s.querySelector('.done').checked;s.classList.toggle('isdone',dn);k+=dn;
  const ex=s.querySelector('.excl').checked;s.classList.toggle('isexcl',ex);x+=ex;}});
 document.getElementById('ndiff').textContent=d;
 document.getElementById('stat').textContent=`확인 ${{k}}/{len(rows)} · 이번에 고침 ${{e}} · 뺌 ${{x}} · ${{msg}}`;}}
function payload(){{const items={{}},v={{}};dirty.forEach((f,id)=>{{const it={{v:ver[id]}};
  f.forEach(k=>it[k]=VAL[k](byId[id]));items[id]=it;v[id]=ver[id];}});return [{{page:PAGE,items}},v];}}
function save(){{clearTimeout(timer);chain=chain.then(saveNow);}}  // one request at a time, in order
async function saveNow(){{if(!dirty.size)return;const [items,v]=payload();msg='저장 중';show();
 try{{const r=await fetch('/save?k='+KEY,{{method:'POST',headers:{{'Content-Type':'application/json'}},body:JSON.stringify(items)}});
  if(r.ok){{for(const id in v) if(ver[id]===v[id]) dirty.delete(id);
   msg=dirty.size?'저장 대기':'저장됨 '+new Date().toLocaleTimeString();}}
  else msg=r.status===403?'저장 실패: 주소의 k= 가 틀렸습니다. 명령 창에 나온 주소로 여세요.'
   :'저장 실패: 파일을 쓰지 못했습니다. 명령 창을 보세요.';}}
 catch(e){{msg='저장 실패: 명령 창의 review_eval.py 가 꺼졌습니다. 다시 실행한 뒤 새로 고치세요.';}} show();}}
function changed(ev){{const s=ev.target.closest('.seg');if(!s)return;const id=s.dataset.id,c=ev.target.classList;
 const k=c.contains('done')?'done':c.contains('excl')?'exclude':'label';  // only what was changed is sent
 ver[id]=(ver[id]||0)+1;if(!dirty.has(id))dirty.set(id,new Set());dirty.get(id).add(k);msg='저장 대기';show();clearTimeout(timer);timer=setTimeout(save,800);}}
// the page may be older than what was saved (reloaded, or opened again): load the saved state, then allow editing
fetch('/state?k='+KEY).then(r=>{{if(!r.ok)throw new Error(r.status===403?'key':'http');return r.json();}}).then(d=>{{
  segs.forEach(s=>{{const id=s.dataset.id;if(id in d.labels) s.querySelector('textarea').value=d.labels[id];
   s.querySelector('.done').checked=!!d.done[id];s.querySelector('.excl').checked=d.exclude.includes(id);}});
  document.querySelectorAll('textarea,input').forEach(el=>el.disabled=false);
  document.addEventListener('input',changed);document.addEventListener('change',changed);msg='';show();}})
 .catch(e=>{{msg=e.message==='key'?'주소의 k= 가 틀렸습니다. 명령 창에 나온 주소로 여세요.'
  :'review_eval.py 가 꺼져 있습니다. 다시 실행한 뒤 새로 고치세요.';show();}});
window.addEventListener('pagehide',()=>{{if(dirty.size) navigator.sendBeacon('/save?k='+KEY,
  new Blob([JSON.stringify(payload()[0])],{{type:'text/plain'}}));}});
window.addEventListener('beforeunload',e=>{{if(dirty.size){{e.preventDefault();e.returnValue='';}}}});
show();
</script></body></html>"""
(OUT / "index.html").write_text(page, encoding="utf-8")


class Handler(SimpleHTTPRequestHandler):
    def __init__(self, *a, **k):
        super().__init__(*a, directory=str(OUT), **k)

    def log_message(self, *a):
        pass

    def do_GET(self):
        u = urlsplit(self.path)
        if parse_qs(u.query).get("k") != [KEY]:
            self.send_error(403)
            return
        if u.path == "/state":
            with lock:
                body = json.dumps(state, ensure_ascii=False).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)
            return
        if u.path != "/index.html" and not re.fullmatch(r"/clips/[\w.-]+\.wav", unquote(u.path)):
            self.send_error(404)
            return
        super().do_GET()

    def do_HEAD(self):
        self.send_error(405)

    def end_headers(self):
        self.send_header("Cache-Control", "no-store")  # always the current page and state, never a cached copy
        super().end_headers()

    def do_POST(self):
        if self.path != f"/save?k={KEY}":
            self.send_error(403 if self.path.startswith("/save") else 404)
            return
        try:  # only the fields changed on the page: another open page or a late request cannot undo other edits
            d = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            page, items = str(d["page"]), d["items"]
            upd = {i: (int(v["v"]), {k: str(v[k]) if k == "label" else bool(v[k])
                                     for k in ("label", "done", "exclude") if k in v})
                   for i, v in items.items() if i in labels}
        except (ValueError, KeyError, TypeError, AttributeError):
            self.send_error(400)
            return
        with lock:  # one save at a time; the shared state changes only once the file is written
            new = {"labels": dict(state["labels"]), "done": dict(state["done"]), "exclude": set(state["exclude"])}
            fresh = {i: v for i, (v, f) in upd.items() if v > seen.get((page, i), 0)}
            for i in fresh:
                f = upd[i][1]
                if "label" in f:
                    new["labels"][i] = f["label"]
                if "done" in f:
                    new["done"][i] = f["done"]
                if "exclude" in f:
                    (new["exclude"].add if f["exclude"] else new["exclude"].discard)(i)
            new["exclude"] = sorted(new["exclude"])
            out = dict(new, saved_at=datetime.now().isoformat(timespec="seconds"),
                       segments=segs)  # which segment, text and audio each label belongs to
            tmp = SAVED.with_suffix(".tmp")
            try:
                tmp.write_text(json.dumps(out, ensure_ascii=False, indent=1), encoding="utf-8")
                tmp.replace(SAVED)
            except OSError as e:
                print(f"저장 실패: {SAVED}: {e}", flush=True)
                self.send_error(500)
                return
            state.update(new)
            seen.update({(page, i): v for i, v in fresh.items()})
        self.send_response(204)
        self.end_headers()


srv = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
url = f"http://127.0.0.1:{srv.server_address[1]}/index.html?k={KEY}"
print(f"평가 {len(rows)}구간(모델과 다른 곳 {n_diff}구간). 페이지: {url}\n끝내려면 Ctrl+C", flush=True)
if not NO_BROWSER:
    threading.Timer(0.5, webbrowser.open, (url,)).start()
try:
    srv.serve_forever()
except KeyboardInterrupt:
    print("끝. 저장된 파일:", SAVED if SAVED.exists() else "(아직 없음)")
