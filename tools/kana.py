"""Read the locally installed SKK dictionary (okuri-nasi entries)."""
import gzip
import json
from pathlib import Path

def build():
    index = {}
    paths = sorted(Path("/usr/share/skk").rglob("SKK-JISYO*"))
    paths = [p for p in paths if p.is_file() and (p.name.endswith(".L") or p.name.endswith(".L.gz") or p.name.endswith(".L.utf8"))]
    if not paths:
        raise RuntimeError("SKK-JISYO.L not installed")
    p = paths[0]
    raw = gzip.decompress(p.read_bytes()) if p.suffix == ".gz" else p.read_bytes()
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        text = raw.decode("euc_jp", errors="replace")
    for line in text.splitlines():
        if line.startswith(";") or " /" not in line:
            continue
        key, rest = line.split(" ", 1)
        if not key or not all("ぁ" <= c <= "ゖ" or c == "ー" for c in key):
            continue
        values = []
        for v in rest.strip().split("/"):
            v = v.split(";", 1)[0]
            if v and not v.startswith("(") and v not in values:
                values.append(v)
        if values:
            index[key] = values[:40]
    return index

if __name__ == "__main__":
    print(json.dumps(build(), ensure_ascii=False))
