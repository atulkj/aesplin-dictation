# Compares the words that each computer wrote with those from Windows.
import glob, json, os, statistics, sys
said = json.load(open("clips/said.json"))
wrote = {os.path.basename(f)[6:-5]: json.load(open(f)) for f in sorted(glob.glob("words/*/words-*.json") + glob.glob("words/words-*.json"))}
windows = next(k for k in wrote if k.startswith("windows")); base = wrote[windows]
for kind in ("medical", "letter"):
    names = [n for n in said if n.startswith(kind)]
    print(f"== {kind}: {len(names)} recordings")
    for os_, mine in wrote.items():
        got = [n for n in names if n in mine]; same = [n for n in got if n in base and mine[n]["text"] == base[n]["text"]]
        speed = statistics.median(mine[n]["best_ms"] for n in got) if got else None
        print(f"{os_:16} wrote {len(got)}, word for word as Windows {len(same)}, typical {speed} ms")
    for n in names:
        texts = {k: m.get(n, {}).get("text") for k, m in wrote.items()}
        if len(set(texts.values())) > 1:
            print("-", n, "| said:", said[n])
            for k, t in texts.items(): print("    ", k, "|", t)
print("== what Windows wrote")
for n in said: print(n, "|", base.get(n, {}).get("text"))
