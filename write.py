# Has Aesplin write every clip with more or less silence around it, and lists what
# MedASR added to it.
import collections, glob, json, os, subprocess, sys, tempfile, time, urllib.request, wave
app, clips = sys.argv[1:3]
data = os.path.join(os.environ["APPDATA"], "com.aesplin.dictation") if os.name == "nt" else os.path.expanduser("~/Library/Application Support/com.aesplin.dictation")
os.makedirs(data + "/models", exist_ok=True)
urllib.request.urlretrieve("https://huggingface.co/handy-computer/medasr-gguf/resolve/main/medasr-Q8_0.gguf", data + "/models/medasr-Q8_0.gguf")
RATE, folder, end = 16000, tempfile.mkdtemp(), time.time() + 18 * 60
silence = lambda ms: bytes(2 * RATE * ms // 1000)
total, odd, texts = 0, [], collections.defaultdict(collections.Counter)
for clip in sorted(glob.glob(clips + "/*.wav")):
    name = os.path.basename(clip)[:-4]
    with wave.open(clip) as w: sound = w.readframes(w.getnframes())
    # Without the voice's own silence at either end.
    loud = [i for i in range(0, len(sound) - 1, 2) if abs(int.from_bytes(sound[i:i + 2], "little", signed=True)) > 200]
    sound = sound[loud[0]:loud[-1] + 2]
    for before in (0, 250):
        for after in (0, 100, 200, 400, 700, 1100):
            if time.time() > end: continue
            path = f"{folder}/x.wav"
            with wave.open(path, "wb") as w:
                w.setnchannels(1); w.setsampwidth(2); w.setframerate(RATE); w.writeframes(silence(before) + sound + silence(after))
            r = subprocess.run([app, "--transcribe-file", path, "--model", "handy-computer/medasr-gguf/medasr-Q8_0.gguf", "--json"], capture_output=True, timeout=120)
            lines = [l for l in r.stdout.decode("utf8", "replace").splitlines() if l.startswith("{")]
            if not lines: print("nothing for", name, before, after, r.returncode, r.stderr.decode("utf8", "replace")[-300:]); continue
            text = json.loads(lines[-1])["text"]; total += 1; texts[name][text] += 1
            if "[" in text or "]" in text: odd.append((name, before, after, text))
print("RESULT written", total, "with a stray bracket", len(odd))
for o in odd: print("ODD", *o, sep=" | ")
by = collections.Counter((b, a) for _, b, a, _ in odd)
print("by silence before and after:", dict(by))
for name, t in texts.items(): print("TEXTS", name, dict(t))
