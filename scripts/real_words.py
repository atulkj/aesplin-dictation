"""Adds words to src-tauri/src/real_words.txt, the list of words that exist.

The second typist replaces only words that are not in it (`garbled_words.rs`).
It has one word a line, in lower case and in order. It was made from:

- General English: SCOWL up to size 60, in American, British and Canadian
  spelling, with its names and abbreviations.
  https://sourceforge.net/projects/wordlist/files/SCOWL/2020.12.07/
- Medical words: those in at least 5 of 28,424 open-access articles, or in 40
  for short ones. All are under CC BY or CC0, and half are case reports or
  about the heart. https://pmc-oa-opendata.s3.amazonaws.com (an article's
  .json file has its licence)
- Drug names: Health Canada's, and the terms of ICD-10-CM, as put together in
  https://github.com/Nordis-Tech/medwer (medwer/data/medical_terms.txt)
- By hand: a few hundred heart and examination terms, and older brand names.

NOTICE credits them. What is in the list already stays, so a word can be added
by hand. Run from the repo root:

    python3 scripts/real_words.py <SCOWL folder> <medical_terms.txt> <articles>

where <articles> is a folder of .txt files.
"""

import re
import sys
import unicodedata
from collections import Counter
from multiprocessing import Pool
from pathlib import Path

LIST = Path(__file__).resolve().parent.parent / "src-tauri/src/real_words.txt"

ARTICLES = 5
# Short words that are rarer than this are mostly abbreviations and slips,
# which are what a garbled word can look like.
ARTICLES_SHORT = 40
SHORT = 6

SCOWL_SIZE = 60
SCOWL_FILE = re.compile(
    r"(english|(american|british|british_z|canadian)(_variant_1)?|variant_1)"
    r"-(words|upper|proper-names|contractions|abbreviations)\.(\d+)"
)
REFERENCES = re.compile(r"\n\s*(\d+\.?\s*)?(references|bibliography|acknowledg)", re.I)


def words(text):
    """The words of a text the way `garbled_words.rs` looks them up."""
    text = re.sub(r"https?://\S+|www\.\S+|\S+@\S+", " ", text)
    text = unicodedata.normalize("NFKD", re.sub("[\u2018\u2019]", "'", text))
    text = re.sub("[\u2010-\u2015\u2212]", "-", text)
    for word in re.split(r"[\s/-]+", text):
        word = word.strip(".,;:!?()[]{}<>\"'\u201c\u201d*†‡§%=+~|")
        word = re.sub("[\u0300-\u036f]", "", word).lower()
        if re.fullmatch("[a-z]+('[a-z]+)?", word):
            yield word.removesuffix("'s")


def article(path):
    """The words of an article, without its references."""
    text = path.read_text("utf-8", "ignore")
    ends = [m.start() for m in REFERENCES.finditer(text)]
    ends = [end for end in ends if end > 0.3 * len(text)]
    return set(words(text[: ends[0]] if ends else text))


def main(scowl, terms, articles):
    found = set(LIST.read_text().split())
    for path in Path(scowl, "final").iterdir():
        name = SCOWL_FILE.fullmatch(path.name)
        if name and int(name[5]) <= SCOWL_SIZE:
            found.update(words(path.read_text("latin-1")))
    found.update(words(Path(terms).read_text("utf-8")))

    counts = Counter()
    with Pool() as pool:
        for one in pool.imap_unordered(article, Path(articles).glob("*.txt"), 50):
            counts.update(one)
    for word, n in counts.items():
        if n >= (ARTICLES_SHORT if len(word) <= SHORT else ARTICLES):
            found.add(word)
    LIST.write_text("".join(f"{word}\n" for word in sorted(found)))


if __name__ == "__main__":
    main(*sys.argv[1:])
