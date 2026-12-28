"""TEMPORARY. Fetches public test recordings, and what is said in them, from where they are published.
usage: fetch.py <corti|eka> <folder> [part parts]. What is said goes to rows.<corti|eka>.json beside the folder."""
import sys, os, json, time, urllib.request, urllib.error
from concurrent.futures import ThreadPoolExecutor
kind, folder = sys.argv[1:3]
part, parts = (int(x) for x in sys.argv[3:5]) if len(sys.argv) > 3 else (0, 1)
os.makedirs(folder, exist_ok=True)
name = {"corti": "corti/med-dictate", "eka": "ekacare/eka-medical-asr-evaluation-dataset"}[kind]
wanted = list(range(24)) if kind == "corti" else [int(x) for x in open(os.path.join(os.path.dirname(__file__), "rows.txt")).read().split()]
wanted = wanted[len(wanted) * part // parts:len(wanted) * (part + 1) // parts]

def get(url):
    for wait in (2, 5, 10, 20, 40, 60, 0):
        try:
            return urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "test"}), timeout=60).read()
        except (urllib.error.URLError, OSError) as error:
            if not wait: raise
            time.sleep(wait)

said = {}
def keep(row):
    sound = row["row"]["audio"][0]
    end = {"audio/wav": ".wav", "audio/mpeg": ".mp3"}[sound["type"]]
    base = row["row"]["id"] if kind == "corti" else "r%d" % row["row_idx"]
    said[base] = {"text": row["row"]["transcription" if kind == "corti" else "text"], "speaker": row["row"].get("speaker")}
    if os.path.exists(os.path.join(folder, base + end)): return
    data = get(sound["src"])
    open(os.path.join(folder, base + end), "wb").write(data)

left = set(wanted)
with ThreadPoolExecutor(6) as pool:
    while left:
        first = min(left)
        d = json.loads(get("https://datasets-server.huggingface.co/rows?dataset=%s&config=en&split=test&offset=%d&length=50" % (name, first)))
        rows = [r for r in d["rows"] if r["row_idx"] in left]
        list(pool.map(keep, rows))
        left = {i for i in left if i >= first + 50}
json.dump(said, open(os.path.join(os.path.dirname(os.path.abspath(folder)), "rows.%s.json" % kind), "w"))
print(kind, len(os.listdir(folder)), "of", len(wanted), "recordings")
