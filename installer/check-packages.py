"""Read Inno Setup 6.7 compressed metadata without loading or launching the installer."""
import json
import hashlib
import lzma
import struct
import sys
import zipfile
import zlib
from pathlib import Path


def block(data, offset):
    checksum, length, compressed = struct.unpack_from("<IQB", data, offset)
    assert zlib.crc32(data[offset + 4:offset + 13]) == checksum
    start = offset + 13
    end = start + length
    payload = bytearray()
    for i in range(start, end, 4100):
        chunk = data[i + 4:min(i + 4100, end)]
        assert zlib.crc32(chunk) == struct.unpack_from("<I", data, i)[0]
        payload.extend(chunk)
    if compressed:
        assert payload[0] == 0x5D
        codec = dict(id=lzma.FILTER_LZMA1, dict_size=struct.unpack_from("<I", payload, 1)[0])
        payload = lzma.LZMADecompressor(format=lzma.FORMAT_RAW, filters=[codec]).decompress(payload[5:])
    return bytes(payload), end


def header(data):
    start = data.rindex(b"Inno Setup Setup Data (6.7.0)")
    meta, end = block(data, start + 117)
    locations, _ = block(data, end)
    return meta, locations


def main(out, version, update_only):
    app = Path(__file__).resolve().parents[1]
    payload = json.loads((out / "payload.json").read_text(encoding="utf-8-sig"))
    expected = {p["name"].replace("\\", "/"): (p["size"], p["sha"].lower()) for p in payload}
    assert len(expected) == 24
    assert {name for name in expected if name.startswith("models/")} == {
        "models/SILERO_VAD_LICENSE.txt", "models/COHERE_MODEL_LICENSE.txt", "models/silero_vad.onnx"
    }
    assert all(name.startswith(("models/", "runtime/")) or name == "soritype.exe" for name in expected)
    assert not any(name.endswith((".py", ".pdb")) or "providers_cuda" in name for name in expected)
    if not update_only:
        with zipfile.ZipFile(out / f"soritype-portable-{version}.zip") as z:
            assert len(z.infolist()) == len(expected)
            for entry in z.infolist():
                assert (entry.file_size, hashlib.sha256(z.read(entry)).hexdigest()) == expected[entry.filename.replace("\\", "/")]
            print("portable", len(expected), "files, verified contents")
    for kind in (["update"] if update_only else ["update", "setup"]):
        exe = out / f"soritype-{kind}-{version}.exe"
        if kind == "update":
            assert exe.stat().st_size <= 64 << 20
        meta, locations = header(exe.read_bytes())
        files = dict(expected)
        marker = version.encode("utf8")
        files["soritype.install"] = len(marker), hashlib.sha256(marker).hexdigest()
        if kind == "setup":
            for name, path in [("setup.cmd", app / "installer/bootstrap.cmd"), ("replacements.txt", app / "replacements.txt")]:
                data = path.read_bytes()
                files[name] = len(data), hashlib.sha256(data).hexdigest()
        # Inno 6.7 stores one 89-byte record per compressed file. External downloads
        # have destination entries but no location records in the installer.
        assert len(locations) == len(files) * 89
        records = [(struct.unpack_from("<Q", locations, i+24)[0], locations[i+40:i+72].hex())
                   for i in range(0, len(locations), 89)]
        for name, pair in files.items():
            dest = ("{app}\\" + name.replace("/", "\\")).encode("utf-16le")
            assert struct.pack("<I", len(dest)) + dest in meta, name
            assert pair in records, name
            records.remove(pair)
        assert not records
        print(kind, len(files), "embedded paths, sizes and SHA-256 records matched")
        (out / (kind+"-list.txt")).write_text("\n".join(sorted(files))+"\n", encoding="utf8")


if __name__ == "__main__":
    main(Path(sys.argv[1]), sys.argv[2], "--update-only" in sys.argv[3:])
