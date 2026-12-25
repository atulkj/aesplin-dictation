# Has the app write every recording, and keeps the words and how long each took.
import glob, json, os, statistics, subprocess, sys, time, urllib.request
app, clips, out = sys.argv[1:4]
home = os.path.expanduser("~")
data = os.path.join(os.environ["APPDATA"], "com.aesplin.dictation") if os.name == "nt" else home + "/Library/Application Support/com.aesplin.dictation"
os.makedirs(data + "/models", exist_ok=True)
models = {"medical": "medasr-gguf/medasr-Q8_0.gguf", "letter": "cohere-transcribe-2.0-nano-gguf/cohere-transcribe-2.0-nano-Q8_0.gguf"}
for m in models.values():
    repo, file = m.split("/")
    urllib.request.urlretrieve(f"https://huggingface.co/handy-computer/{repo}/resolve/main/{file}", f"{data}/models/{file}")
wrote = {}
for clip in sorted(glob.glob(clips + "/*.wav")):
    name = os.path.basename(clip)[:-4]; kind = name.split("-")[0]
    r = subprocess.run([app, "--transcribe-file", clip, "--model", "handy-computer/" + models[kind], "--json", "--repeat", "3"], capture_output=True, timeout=300)
    lines = [l for l in r.stdout.decode("utf8", "replace").splitlines() if l.startswith("{")]
    if not lines: print("nothing for", name, r.returncode, r.stderr.decode("utf8", "replace")[-400:]); continue
    said = json.loads(lines[-1]); wrote[name] = {k: said[k] for k in ("text", "best_ms", "audio_secs", "bound_backend")}
json.dump(wrote, open(out, "w"), indent=1)
for kind in models:
    mine = [w for n, w in wrote.items() if n.startswith(kind)]
    if mine: print(kind, len(mine), "recordings,", mine[0]["bound_backend"], ", typical", statistics.median(w["best_ms"] for w in mine), "ms for", round(statistics.median(w["audio_secs"] for w in mine), 1), "s of speech")
