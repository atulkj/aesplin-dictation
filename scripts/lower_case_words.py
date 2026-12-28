"""Makes src-tauri/src/lower_case_words.txt, the words that are written in lower
case in the middle of a sentence (see `caret_context.rs`).

A word is in it when it is written that way:

- in SCOWL up to size 60, in American, British and Canadian spelling, unless it
  is a name too ("Bill"), or articles nearly always give it a capital ("Google").
  https://sourceforge.net/projects/wordlist/files/SCOWL/2020.12.07/
- in medical articles, in at least 3 (10 for a name) and most of the time. That
  adds medical words and generic drug names, and says which of SCOWL's names are
  mostly words ("White", but not "Graves"). The articles are 20,000 from the PubMed
  Central Open Access Subset, half of them case reports and all under CC BY or
  CC0. https://pmc-oa-opendata.s3.amazonaws.com (an article's .json file has
  its licence)

NOTICE credits them. Any other word keeps its capital. If a name loses its
capital, put it in KEEP below and take it out of the list. If a word keeps one,
put it in LOWER and in the list. Run from the repo root, where <articles> is a folder of .txt files:

    python3 scripts/lower_case_words.py <SCOWL folder> <articles>
"""

import re
import sys
from collections import Counter
from multiprocessing import Pool
from pathlib import Path

LIST = Path(__file__).resolve().parent.parent / "src-tauri/src/lower_case_words.txt"

# Mostly a month, "Wells score" and "Pap test" in a dictation.
KEEP = {"march", "pap", "wells"}
# New drugs, the first part of "didn't" and the like, and words that articles
# mostly have in the names of departments, journals and places.
LOWER = set(
    """
    mavacamten tirzepatide
    aren couldn didn doesn hadn hasn haven isn shouldn wasn weren wouldn
    cardiology dentistry gynaecology gynecology medicine neurology obstetrics
    optometry orthopaedics paediatrics pediatrics pharmacology radiology
    am appendix beard brown cancer centre church city college
    department division east eastern eclectic fan figure guy guys hay hi
    house hung infirmary intern jeans joy kit lamb license location masters media
    nature nip north northern onions pant pants perm physics police professor
    rheumatism road rush rusty sang school science sect severance shin sitter
    snow society south southern sprint station street sun sung table tan thorn
    union university van walker wan web welfare west wheeling wit wood
    """.split()
)

ARTICLES = 3
# For a word that is a name too.
ARTICLES_NAME = 10
SCOWL_SIZE = 60
NAMES_SIZE = 70
SCOWL_FILE = re.compile(
    r"(?:english|(?:american|british|british_z|canadian)(?:_variant_1)?|variant_1)"
    r"-(words|upper|proper-names)\.(\d+)"
)
REFERENCES = re.compile(r"\n\s*(\d+\.?\s*)?(references|bibliography|acknowledg)", re.I)
# A word after a word in lower case or a comma, so not the first of a sentence.
MID_SENTENCE = re.compile(r"(?<=[a-z,] )[A-Za-z]+(?=[ ,.;:)'-])")


def article(path):
    """The words an article has mid-sentence, in lower case and with a capital."""
    text = path.read_text("utf-8", "ignore")
    ends = [m.start() for m in REFERENCES.finditer(text)]
    ends = [end for end in ends if end > 0.3 * len(text)]
    words = set(MID_SENTENCE.findall(text[: ends[0]] if ends else text))
    return (
        {w for w in words if w.islower()},
        {w.lower() for w in words if w[0].isupper() and w[1:].islower()},
    )


def main(scowl, articles):
    words, names = {"a"}, set()
    for path in Path(scowl, "final").iterdir():
        file = SCOWL_FILE.fullmatch(path.name)
        if not file:
            continue
        found = {w.removesuffix("'s") for w in path.read_text("latin-1").split()}
        if file[1] == "words" and int(file[2]) <= SCOWL_SIZE:
            words |= {w for w in found if re.fullmatch("[a-z]{2,}", w)}
        elif file[1] != "words" and int(file[2]) <= NAMES_SIZE:
            names |= {w.lower() for w in found}

    lower, capital = Counter(), Counter()
    with Pool() as pool:
        for one in pool.imap_unordered(article, Path(articles).glob("*.txt"), 50):
            lower.update(one[0])
            capital.update(one[1])

    def is_lower_case(word):
        """Whether it is a word, going by how the articles write it."""
        share = lower[word] / max(1, lower[word] + capital[word])
        if word in words and word not in names:
            return share > 0.3 or capital[word] < 10
        if word in names:
            return lower[word] >= ARTICLES_NAME and share > 0.7
        return lower[word] >= ARTICLES and share > 0.6

    found = {w for w in words | set(lower) if len(w) > 1 or w == "a"}
    found = {w for w in found if is_lower_case(w)} - KEEP | LOWER
    LIST.write_text("".join(f"{word}\n" for word in sorted(found)))


if __name__ == "__main__":
    main(*sys.argv[1:])
