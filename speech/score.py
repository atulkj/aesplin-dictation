"""TEMPORARY. Counts the wrong words in what run.swift wrote, set by set, and prints numbers only.
usage: score.py <folder with results> [folder with rows.corti.json and rows.eka.json]"""
import sys, os, re, json, glob
here = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, here)
import texts as T
from rapidfuzz.distance import Levenshtein as L
refs = json.load(open(here + "/refs.json")); out = sys.argv[1]; real = sys.argv[2] if len(sys.argv) > 2 else None

def wrong(pair, ref, hyp):
    r, h = pair(ref, hyp); r, h = r.split(), h.split(); return L.distance(r, h), len(r)
def plain(ref, hyp): return T.harmonise(T.canon(ref), T.canon(re.sub(r"\{[^}]*\}", " ", hyp)))
# Real dictations: the spoken commands go out of both texts, and numbers and units are brought to one form.
CMD = re.compile(r"\b(?:full stop|period|comma|semi ?colon|colon|new paragra(?:ph|pah)|new paragrpah|next paragraph|new line|next line|newline|question mark|exclamation (?:mark|point)|(?:open|closed?|left|right|end) (?:parenthes[ei]s|brackets?|quotes?|quotations?(?: marks?)?)|forward slash|slash|hyphen|dash)\b[.,;:]?", re.I)
UNIT = [(r"\bgrams?\b", "g"), (r"\bdeciliters?\b", "dl"), (r"\bmicroliters?\b", "mcl"), (r"\blit(?:er|re)s?\b", "l"), (r"\bminutes?\b|\bmins?\b", "min"), (r"\bmeters? squared\b|\bsquare meters?\b|\bm 2\b|\bm2\b", "msq"), (r"\bmm l\b|\bmmol l\b", "mmol l"), (r"\bcentimeteres\b", "cm"), (r"\bhours?\b|\bhrs?\b", "hour")]
def clean(s): s = re.sub(r"\{[^}]*\}", " qqq ", s); s = CMD.sub(" qqq ", s); return re.sub(r"\s+", " ", s)
def canon(s):
    s = s.replace("\u2019", "'"); s = re.sub(r"\bfourty\b", "forty", s, flags=re.I); s = re.sub(r"\balong[- ]standing\b", "a longstanding", s, flags=re.I); s = re.sub(r"epigastrric", "epigastric", s, flags=re.I); s = re.sub(r"farenheight", "fahrenheit", s, flags=re.I); s = re.sub(r"ninety eighty point", "ninety eight point", s, flags=re.I)
    s = re.sub(r"\bL C x\b", "LCX", s); s = T.canon(clean(s)); s = re.sub(r"\s*\bqqq\b\s*", " ", s); s = re.sub(r"(\d) out of (?=\d)", r"\1 over ", s); s = re.sub(r"\b(january|february|march|april|may|june|july|august|september|october|november|december) (\d{1,2})(?:st|nd|rd|th)\b", r"\1 \2", s)
    for x, y in UNIT: s = re.sub(x, y, s)
    s = re.sub(r"\b(\d+)\.0\b", r"\1", s); s = re.sub(r"(?<=\d) x (?=\d)", " by ", s); s = re.sub(r"\b(\d) to 0\b", r"\g<1>0", s)
    s = s.replace("%", " "); s = re.sub(r"\bper\b", " ", s); s = re.sub(r"\b20 over (\d\d)\b", r"20\1", s); return re.sub(r"\s+", " ", s).strip()
def dictated(ref, hyp): return T.harmonise(canon(ref), canon(hyp))

w = lambda t: re.findall(r"[a-z]+", t.lower())
for f in sorted(glob.glob(out + "/*.json")):
    name = os.path.basename(f)[:-5]; d = json.load(open(f)); base = name.split(".")[1 if name.startswith(("speech.", "dictation.")) else 0]
    base = re.sub(r"\d+$", "", base); text = lambda i, k="medical": d[i] if isinstance(d[i], str) else d[i].get(k, d[i].get("text", ""))
    if base in ("hard", "notes"):
        r = {i: wrong(plain, refs[base][i]["ref"], text(i)) for i in d if i in refs[base]}
        print(name, "|", len(r), "recordings, wrong", sum(a for a, b in r.values()), "of", sum(b for a, b in r.values()), "|", " ".join("%s:%d/%d" % (i, a, b) for i, (a, b) in sorted(r.items())) if base == "notes" else "")
    elif base in ("nn_clean", "nn_clinic"):
        t = {}
        for i in d:
            c = refs["nn"][i]; k = "said now" if "now" in w(c["ref"]) else "said new" if "new" in w(c["ref"]) and c["kind"] == "new" else "said no"; x = t.setdefault(k, [0, 0]); x[1] += 1
            x[0] += all(w(text(i)).count(q) == w(c["ref"]).count(q) for q in ("no", "new", "now"))
        print(name, "| right:", ", ".join("%s %d of %d" % (k, a, b) for k, (a, b) in sorted(t.items())))
    elif base in ("brand_clean", "brand_clinic"):
        t = {}
        for i in d: k = refs["brand"][i]["key"]; x = t.setdefault(k, [0, 0]); x[1] += 1; x[0] += k in re.sub(r"[^a-z ]", "", text(i).lower())
        print(name, "| names right", sum(a for a, b in t.values()), "of", sum(b for a, b in t.values()), "|", " ".join("%s:%d/%d" % (k, a, b) for k, (a, b) in sorted(t.items())))
    elif base == "corti" and real:
        rows = json.load(open(real + "/rows.corti.json")); r = {i: wrong(dictated, rows[i]["text"], text(i)) for i in d if i in rows}
        print(name, "|", len(r), "dictations, wrong", sum(a for a, b in r.values()), "of", sum(b for a, b in r.values()), "|", " ".join("%s:%d/%d" % (i.replace("sample_", ""), a, b) for i, (a, b) in sorted(r.items())))
    elif base == "eka" and real:
        rows = json.load(open(real + "/rows.eka.json")); t = {}; r = {i: wrong(plain, rows[i]["text"], text(i)) for i in d if i in rows}
        for i, (a, b) in r.items(): x = t.setdefault(rows[i]["speaker"], [0, 0]); x[0] += a; x[1] += b
        print(name, "|", len(r), "sentences, wrong", sum(a for a, b in r.values()), "of", sum(b for a, b in r.values()), "| by person", " ".join("%s:%d/%d" % (k, a, b) for k, (a, b) in sorted(t.items(), key=lambda x: str(x[0]))))
    empty = [i for i in d if not text(i).strip()]
    if empty: print("   without text:", len(empty), "|", sorted({str(d[i].get("engine")) for i in empty if isinstance(d[i], dict)})[:3])
