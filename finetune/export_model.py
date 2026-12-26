"""Turn a training result into the two app models: gpu_int8 (NVIDIA GPU) and int8 (CPU).

  .\\run.cmd export_model.py run1                 work/runs/run1/best -> work/models/run1/{gpu_int8,int8}
  .\\run.cmd export_model.py <model folder> [--out <folder>] [--zip] [--keep]

Steps (the same as for the app's own models):
  1. ONNX fp32: encoder.onnx (encoder + projector + every decoder layer's cross-attention K/V) and decoder.onnx
     (one token per call with a KV cache, logits of the last position only), opset 18, batch 1
  2. int8 (CPU): dynamic int8 MatMuls; the encoder FFN down_proj MatMuls (48) stay fp32 - in int8 they wrote
     numbers in Hangul and dropped words (FLEURS CER 4.7 -> 6.0 %)
  3. gpu_int8 (NVIDIA): fp16, then int8 weight-only MatMulNBits (block 32); 1x1 convolutions of the encoder are
     rewritten as MatMul (same math; cuDNN would otherwise prepare every new input length, ~80 ms)
Each folder gets encoder.onnx, decoder.onnx, mel_filters.npy, vocab.json, LICENSE.txt, NOTICE.txt.
--zip also writes <name>/gpu_int8.zip and int8.zip (for setup.cmd -ModelRepo, see docs/ADVANCED.md).
Takes a few minutes and about 8 GB of disk while it runs (intermediate fp32/fp16 files are deleted unless --keep).
"""
import argparse
import json
import logging
import re
import shutil
import sys
import zipfile
from pathlib import Path

import numpy as np

from common import msg, LANG
from common import MODEL_ID, OUT_MODELS, REPO, RUNS

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("run", help="run name under work/runs, or a folder with a transformers model")
ap.add_argument("--out", default=None, help="output folder (default work/models/<run name>)")
ap.add_argument("--zip", action="store_true")
ap.add_argument("--keep", action="store_true", help="keep the fp32 / fp16 ONNX files")
args = ap.parse_args()
src = (RUNS / args.run / "best" if (RUNS / args.run / "best").exists() else Path(args.run)).resolve()
if not (src / "config.json").exists():
    sys.exit(msg(f"학습 결과를 찾지 못했습니다: {src} (train.py 가 끝까지 돌았는지 확인)",
                 f"Training output missing: {src}. Check that train.py finished."))
marker = src / "language.txt"
if marker.exists() and marker.read_text(encoding="utf-8").strip() != LANG:
    sys.exit(msg("학습 언어가 다릅니다. SORITYPE_FT_WORK 를 학습한 폴더로 지정하세요.",
                 "Language mismatch. Set SORITYPE_FT_WORK to the folder used for training."))
name = src.parent.name if src.name == "best" else src.name  # runs/run1/best -> run1
out = (Path(args.out) if args.out else OUT_MODELS / name).resolve()
tmp = out / "_build"
FILES = ("encoder.onnx", "decoder.onnx", "mel_filters.npy", "vocab.json", "LICENSE.txt", "NOTICE.txt")
if (tmp / "old").is_dir() and any((tmp / "old").iterdir()):
    sys.exit(msg(f"지난번에 되돌리지 못한 이전 모델이 {tmp / 'old'} 에 있습니다. {out} 로 옮기거나 지운 뒤 다시 실행하세요.",
                 f"Restore or remove the previous model in {tmp / 'old'} before trying again."))
for p in (out / "int8", out / "gpu_int8", tmp):  # the folders this script replaces
    if p == src or p in src.parents or src in p.parents:
        sys.exit(msg(f"내보낼 곳({out})이 학습 결과 폴더({src})와 겹칩니다. --out 으로 다른 폴더를 주세요.",
                     f"{out} overlaps {src}. Choose another --out folder."))
    ok = FILES + ("SOURCE.txt",) if p != tmp else ("fp32", "fp16", "int8", "gpu_int8", "old")
    extra = [q.name for q in p.iterdir() if q.name not in ok] if p.is_dir() else []
    if extra:
        sys.exit(msg(f"{p} 에 모델이 아닌 파일이 있어 덮어쓰지 않습니다({', '.join(extra[:3])}). --out 으로 다른 폴더를 주세요.",
                     f"Unrelated files in {p}. Choose another --out folder."))
logging.getLogger().setLevel(logging.WARNING)


def export_fp32(dst):
    import torch
    from torch import nn
    from transformers import AutoModelForSpeechSeq2Seq, AutoProcessor
    from transformers.models.cohere_asr_v2.modeling_cohere_asr_v2 import apply_rotary_pos_emb

    from asr_engine import prompt
    PROMPT = prompt(LANG)

    model = AutoModelForSpeechSeq2Seq.from_pretrained(src, dtype=torch.float32).eval().requires_grad_(False)
    processor = AutoProcessor.from_pretrained(src if (src / "tokenizer.json").exists() else MODEL_ID)
    dec = model.model.decoder
    NL, H, KVH, D = len(dec.layers), 8, 4, 128
    sa0, ca0 = dec.layers[0].self_attn, dec.layers[0].encoder_attn
    assert ca0.k_proj.out_features == H * D and sa0.k_proj.out_features == KVH * D, "unexpected model shape"

    class Encoder(nn.Module):
        def __init__(self):
            super().__init__()
            self.enc, self.proj, self.layers = model.model.encoder, model.model.multi_modal_projector, dec.layers

        def forward(self, input_features):
            e = self.proj(self.enc(input_features).last_hidden_state)
            outs = []
            for layer in self.layers:
                ca = layer.encoder_attn
                outs += [ca.k_norm(ca.k_proj(e).view(1, -1, H, D)).transpose(1, 2),
                         ca.v_proj(e).view(1, -1, H, D).transpose(1, 2)]
            return tuple(outs)

    def attend(q, k, v, scale, mask=None):
        w = torch.matmul(q, k.transpose(-1, -2)) * scale
        if mask is not None:
            w = w + mask
        return torch.matmul(torch.softmax(w, dim=-1), v)

    class Decoder(nn.Module):
        def __init__(self):
            super().__init__()
            self.dec, self.proj_out = dec, model.proj_out  # submodules: weights become initializers (quantizable)

        def forward(self, input_ids, *kv):
            d = self.dec
            cross, past = kv[:2 * NL], kv[2 * NL:]
            S, P = input_ids.shape[1], past[0].shape[2]
            x = d.embed_tokens(input_ids)
            pos = (torch.arange(S, device=x.device) + P)[None]
            cos, sin = d.rotary_emb(x, pos)
            kpos = torch.arange(P + S, device=x.device)[None, :]
            mask = torch.where(kpos > pos[0][:, None], torch.tensor(-1e9), torch.tensor(0.0))[None, None]
            presents = []
            for i, layer in enumerate(d.layers):
                sa, ca = layer.self_attn, layer.encoder_attn
                h = layer.input_layernorm(x)
                q = sa.q_norm(sa.q_proj(h).view(1, S, H, D)).transpose(1, 2)
                k = sa.k_norm(sa.k_proj(h).view(1, S, KVH, D)).transpose(1, 2)
                v = sa.v_proj(h).view(1, S, KVH, D).transpose(1, 2)
                q, k = apply_rotary_pos_emb(q, k, cos, sin)
                k = torch.cat([past[2 * i], k], dim=2)
                v = torch.cat([past[2 * i + 1], v], dim=2)
                presents += [k, v]
                a = attend(q, k.repeat_interleave(H // KVH, dim=1), v.repeat_interleave(H // KVH, dim=1),
                           sa.scaling, mask)
                x = x + sa.o_proj(a.transpose(1, 2).reshape(1, S, H * D))
                h = layer.post_attention_layernorm(x)
                q = ca.q_norm(ca.q_proj(h).view(1, S, H, D)).transpose(1, 2)
                a = attend(q, cross[2 * i], cross[2 * i + 1], ca.scaling)
                x = x + ca.o_proj(a.transpose(1, 2).reshape(1, S, H * D))
                x = x + layer.mlp(layer.final_layernorm(x))
            return (self.proj_out(d.norm(x)[:, -1]), *presents)

    enc_m, dec_m = Encoder().eval(), Decoder().eval()
    feats = processor.apply_transcription_request([np.random.randn(16000 * 4).astype(np.float32) * 0.05],
                                                  language=LANG)["input_features"].float()
    cross_n = [f"cross_{t}.{i}" for i in range(NL) for t in ("k", "v")]
    past_n = [f"past_{t}.{i}" for i in range(NL) for t in ("k", "v")]
    pres_n = [f"present_{t}.{i}" for i in range(NL) for t in ("k", "v")]
    dst.mkdir(parents=True, exist_ok=True)
    with torch.no_grad():
        torch.onnx.export(enc_m, (feats,), dst / "encoder.onnx", input_names=["input_features"], output_names=cross_n,
                          dynamic_axes={"input_features": {1: "frames"}, **{n: {2: "enc_len"} for n in cross_n}},
                          opset_version=18, dynamo=False)
        cross = enc_m(feats)
        past = tuple(torch.zeros(1, KVH, 0, D) for _ in range(2 * NL))
        torch.onnx.export(dec_m, (torch.tensor([PROMPT]), *cross, *past), dst / "decoder.onnx",
                          input_names=["input_ids", *cross_n, *past_n], output_names=["logits", *pres_n],
                          dynamic_axes={"input_ids": {1: "seq"}, **{n: {2: "enc_len"} for n in cross_n},
                                        **{n: {2: "past_len"} for n in past_n},
                                        **{n: {2: "total_len"} for n in pres_n}},
                          opset_version=18, dynamo=False)
    np.save(dst / "mel_filters.npy", np.asarray(processor.feature_extractor.mel_filters, dtype=np.float32))
    tok = processor.tokenizer
    (dst / "vocab.json").write_text(json.dumps(tok.convert_ids_to_tokens(list(range(len(tok)))), ensure_ascii=False),
                                    encoding="utf-8")


def quantize_int8(fp32, dst):
    import onnx
    from onnxruntime.quantization import QuantType, quantize_dynamic

    keep_re = re.compile(r"/enc/layers\.\d+/feed_forward[12]/down_proj")
    dst.mkdir(parents=True, exist_ok=True)
    for part in ("encoder", "decoder"):
        g = onnx.load(fp32 / f"{part}.onnx", load_external_data=False).graph
        keep = [n.name for n in g.node if part == "encoder" and n.op_type == "MatMul" and keep_re.search(n.name)]
        if part == "encoder" and len(keep) != 48:
            sys.exit(msg(f"인코더 down_proj 노드를 {len(keep)}개 찾았습니다(48개여야 함). 모델 구조가 다릅니다.",
                        f"Expected 48 encoder down_proj nodes. Found {len(keep)}."))
        quantize_dynamic(fp32 / f"{part}.onnx", dst / f"{part}.onnx", op_types_to_quantize=["MatMul"],
                         per_channel=True, weight_type=QuantType.QInt8, nodes_to_exclude=keep,
                         extra_options={"MatMulConstBOnly": True})


def to_fp16(fp32, dst):
    import onnx
    from onnxruntime.transformers.float16 import convert_float_to_float16

    dst.mkdir(parents=True, exist_ok=True)
    for part in ("encoder", "decoder"):
        m = convert_float_to_float16(onnx.load(fp32 / f"{part}.onnx"), keep_io_types=False, disable_shape_infer=False)
        onnx.save(m, dst / f"{part}.onnx")


def quantize_nbits(fp16, dst, bits=8, block=32):
    import onnx
    from onnxruntime.quantization.matmul_nbits_quantizer import DefaultWeightOnlyQuantConfig, MatMulNBitsQuantizer

    dst.mkdir(parents=True, exist_ok=True)
    for part in ("encoder", "decoder"):
        cfg = DefaultWeightOnlyQuantConfig(block_size=block, is_symmetric=True, bits=bits)
        q = MatMulNBitsQuantizer(onnx.load(fp16 / f"{part}.onnx"), bits=bits, block_size=block, is_symmetric=True,
                                 algo_config=cfg)
        q.process()
        q.model.save_model_to_file(str(dst / f"{part}.onnx"), use_external_data_format=False)


def conv1x1_to_matmul(path):
    """Rewrite pointwise Conv nodes (1-D [O,C,1] and 2-D [O,C,1,1], group 1, stride 1, no padding) as MatMul (+Add)."""
    import onnx
    from onnx import helper, numpy_helper

    m = onnx.load(path)
    g = m.graph
    inits = {i.name: i for i in g.initializer}
    nodes, new_inits, n1, n2, replaced = [], [], 0, 0, set()
    for n in g.node:
        a = {x.name: helper.get_attribute_value(x) for x in n.attribute}
        w = inits.get(n.input[1]) if n.op_type == "Conv" else None
        ok = (w is not None and a.get("group", 1) == 1 and set(a.get("strides", [1])) == {1}
              and set(a.get("dilations", [1])) == {1} and set(a.get("pads", [0])) == {0}
              and a.get("auto_pad", b"NOTSET") in (b"NOTSET", "NOTSET"))
        dims = list(w.dims) if w is not None else []
        bias = numpy_helper.to_array(inits[n.input[2]]) if ok and len(n.input) >= 3 else None
        if ok and dims[2:] == [1]:  # x[B,C,T]: MatMul(W[O,C], x) + b[O,1]
            wn = n.name + "_mm_w"
            new_inits.append(numpy_helper.from_array(numpy_helper.to_array(w).reshape(dims[0], dims[1]), wn))
            mm = n.output[0] if bias is None else n.name + "_mm_out"
            nodes.append(helper.make_node("MatMul", [wn, n.input[0]], [mm], name=n.name + "_mm"))
            if bias is not None:
                new_inits.append(numpy_helper.from_array(bias.reshape(-1, 1), n.name + "_mm_b"))
                nodes.append(helper.make_node("Add", [mm, n.name + "_mm_b"], [n.output[0]], name=n.name + "_mm_add"))
            n1 += 1
        elif ok and dims[2:] == [1, 1]:  # x[B,C,H,W]: NHWC, MatMul(x, W^T) + b, back to NCHW
            wn, t1, mm = n.name + "_mm_w", n.name + "_nhwc", n.name + "_mm_out"
            new_inits.append(numpy_helper.from_array(
                numpy_helper.to_array(w).reshape(dims[0], dims[1]).T.copy(), wn))
            nodes.append(helper.make_node("Transpose", [n.input[0]], [t1], name=n.name + "_t1", perm=[0, 2, 3, 1]))
            nodes.append(helper.make_node("MatMul", [t1, wn], [mm], name=n.name + "_mm"))
            if bias is not None:
                new_inits.append(numpy_helper.from_array(bias, n.name + "_mm_b"))
                nodes.append(helper.make_node("Add", [mm, n.name + "_mm_b"], [n.name + "_mm_bias"],
                                              name=n.name + "_mm_add"))
                mm = n.name + "_mm_bias"
            nodes.append(helper.make_node("Transpose", [mm], [n.output[0]], name=n.name + "_t2", perm=[0, 3, 1, 2]))
            n2 += 1
        else:
            nodes.append(n)
            continue
        replaced.update(n.input[1:])
    still = {i for x in nodes for i in x.input}
    keep = [i for i in g.initializer if i.name not in replaced or i.name in still]
    del g.node[:]
    g.node.extend(nodes)
    del g.initializer[:]
    g.initializer.extend(keep + new_inits)
    onnx.checker.check_model(m, full_check=False)
    onnx.save(m, path)
    return n1 + n2


NOTICE = """Fine-tuned from Cohere Transcribe 2.0 nano (CohereLabs/cohere-transcribe-2.0-nano), Apache License 2.0
(LICENSE.txt). https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano

Modified: fine-tuned on the owner's own recordings with soritype's finetune scripts
(https://github.com/bluekds/soritype); converted to ONNX (encoder / decoder split) and quantized - {how}.
mel_filters.npy and vocab.json are taken from the original processor and tokenizer.
Not affiliated with or endorsed by Cohere.
"""
HOW = {"int8": "dynamic int8; the encoder FFN down_proj MatMuls (all 24 layers) kept in fp32",
       "gpu_int8": "int8 weight-only MatMulNBits (block 32) with fp16 activations; in the encoder, 1x1 convolutions "
                   "are written as MatMul (same weights and math)"}

print(f"{src} -> {out}", flush=True)
if tmp.exists():
    shutil.rmtree(tmp)
for step, fn in ((msg("1/4 ONNX 내보내기 (fp32)",
                      "1/4 Export ONNX (fp32)"), lambda: export_fp32(tmp / "fp32")),
                 (msg("2/4 CPU 모델 int8",
                      "2/4 CPU model int8"), lambda: quantize_int8(tmp / "fp32", tmp / "int8")),
                 ("3/4 fp16", lambda: to_fp16(tmp / "fp32", tmp / "fp16")),
                 (msg("4/4 GPU 모델 gpu_int8",
                      "4/4 GPU model gpu_int8"), lambda: quantize_nbits(tmp / "fp16", tmp / "gpu_int8"))):
    print(step, "...", flush=True)
    fn()
n = conv1x1_to_matmul(tmp / "gpu_int8" / "encoder.onnx")
if n != 50:
    print(msg(f"주의: 1x1 합성곱 {n}개를 바꿨습니다(앱 기본 모델은 50개).",
              f"Converted {n} convolutions. Expected 50."))
for v in ("int8", "gpu_int8"):
    for f in ("mel_filters.npy", "vocab.json"):
        shutil.copy(tmp / "fp32" / f, tmp / v / f)
    shutil.copy(REPO / "models" / "COHERE_MODEL_LICENSE.txt", tmp / v / "LICENSE.txt")
    (tmp / v / "NOTICE.txt").write_text(NOTICE.format(how=HOW[v]) + f"\nTraining language: {LANG}\n", encoding="utf-8")
# only now replace an earlier export (folders and zips move aside first and come back if anything fails)
old, moved, placed = tmp / "old", [], []
old.mkdir()
try:
    for v in ("int8", "gpu_int8"):
        for p in (out / v, out / f"{v}.zip"):
            if p.exists():
                p.replace(old / p.name)
                moved.append(p)
        (tmp / v).replace(out / v)
        placed.append(out / v)
except OSError as e:
    for p in placed:
        shutil.rmtree(p, ignore_errors=True)
    for p in moved:
        try:
            if not p.exists():
                (old / p.name).replace(p)
        except OSError:
            pass
    if any(old.iterdir()):
        sys.exit(msg(f"새 모델로 바꾸지 못했습니다: {e}\n이전 모델이 {old} 에 있습니다. {out} 의 파일을 연 프로그램을 닫고 "
                 f"그것을 {out} 로 옮긴 뒤 다시 실행하세요.",
                     f"Export failed: {e}\nClose files in {out} and restore the previous model from {old}."))
    shutil.rmtree(tmp, ignore_errors=True)
    sys.exit(msg(f"새 모델로 바꾸지 못해 이전 것을 되돌렸습니다: {e}\n{out} 의 파일을 연 프로그램을 닫고 다시 실행하세요.",
                 f"Restored the previous model: {e}\nClose files in {out} and try again."))
shutil.rmtree(old)
if not args.keep:
    shutil.rmtree(tmp)
for v in ("gpu_int8", "int8"):
    size = sum(p.stat().st_size for p in (out / v).iterdir()) / 1e6
    print(f"{v}: {size:.0f} MB")
    if args.zip:
        with zipfile.ZipFile(out / f"{v}.zip", "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
            z.writestr(zipfile.ZipInfo(f"{v}/"), "")
            for f in FILES:  # only the model files, whatever else may be in the folder
                z.write(out / v / f, f"{v}/{f}")
        print(f"  -> {out / (v + '.zip')}")
print(msg(f"\n다음: .\\run.cmd check_model.py {name if not args.out else out}   (원본 모델과 비교)",
          f"\nNext: .\\run.cmd check_model.py {name if not args.out else out}"))
