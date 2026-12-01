"""Splits Project Gutenberg story collections into the stories/ files.

Usage: python3 -I tools/extract_stories.py <dir with 11339-0.txt 1597-0.txt 2591-0.txt> stories

Each output file holds one story per block: a line "%% Title", then the text.
Stories longer than MAX_WORDS are left out, so every story is a short read.
"""
import os
import re
import sys

MAX_WORDS = 3000


def body(path):
    text = open(path, encoding="utf-8-sig").read().replace("\r\n", "\n")
    lines = text.split("\n")
    start = next(i for i, l in enumerate(lines) if l.startswith("*** START OF"))
    end = next(i for i, l in enumerate(lines) if l.startswith("*** END OF"))
    return lines[start + 1:end]


def norm(title):
    return re.sub(r"[^a-z0-9]", "", title.lower().replace("’", "'"))


def split(lines, titles, start):
    """Finds each title as a line of its own, in order, from line `start`."""
    keys = [norm(t) for t in titles]
    marks = []
    i = start
    for key, title in zip(keys, titles):
        while i < len(lines) and norm(lines[i]) != key:
            i += 1
        if i == len(lines):
            print("missing:", title, file=sys.stderr)
            i = marks[-1][0] + 1 if marks else start
            continue
        marks.append((i, title))
        i += 1
    stories = []
    for n, (at, title) in enumerate(marks):
        stop = marks[n + 1][0] if n + 1 < len(marks) else len(lines)
        stories.append((title, lines[at + 1:stop]))
    return stories


def clean(lines):
    text = "\n".join(lines)
    text = re.sub(r"\[Illustration[^\]]*\]", "", text, flags=re.S)
    text = re.sub(r"\n\s*\*{3,}\s*\n.*", "\n", text, flags=re.S)  # trailing notes
    text = re.sub(r"\n\s*(THE END|FOOTNOTES?:?)\s*\n.*", "\n", text, flags=re.S)
    text = re.sub(r"\n\s*(ILLUSTRATIONS|End of the Project Gutenberg).*", "\n", text, flags=re.S)
    text = re.sub(r"_([^_]+)_", r"\1", text)
    text = re.sub(r"\n{3,}", "\n\n", text)
    return text.strip("\n")


def titlecase(title):
    small = {"a", "an", "and", "the", "of", "in", "on", "to", "with", "his", "her", "at", "for", "by", "or"}
    words = title.strip().lower().split()
    return " ".join(w if i and w in small else w[:1].upper() + w[1:] for i, w in enumerate(words))


def contents(lines, first, last):
    """Title lines from the CONTENTS block."""
    a = next(i for i, l in enumerate(lines) if l.strip().startswith(first))
    b = next(i for i in range(a + 1, len(lines)) if lines[i].strip().startswith(last))
    return [l.strip() for l in lines[a + 1:b] if l.strip()]


def write(path, stories, author):
    kept = 0
    with open(path, "w", encoding="utf-8") as out:
        out.write(f"# {author}\n")
        for title, text in stories:
            if not text or len(text.split()) > MAX_WORDS:
                continue
            out.write(f"%% {titlecase(title)}\n{text}\n")
            kept += 1
    print(path, kept, "of", len(stories))


def main(src, dst):
    os.makedirs(dst, exist_ok=True)

    lines = body(os.path.join(src, "11339-0.txt"))
    titles = contents(lines, "CONTENTS", "LIST OF ILLUSTRATIONS")
    titles = [t for t in titles if not t.startswith(("PAGE", "INTRODUCTION"))]
    start = max(i for i, l in enumerate(lines) if l.strip() == "ÆSOP'S FABLES")
    stories = [(t, clean(s)) for t, s in split(lines, titles, start)]
    write(os.path.join(dst, "aesop.txt"), stories, "Aesop (tr. V. S. Vernon Jones)")

    lines = body(os.path.join(src, "1597-0.txt"))
    titles = contents(lines, "CONTENTS", "THE EMPEROR'S NEW CLOTHES")
    start = next(i for i, l in enumerate(lines) if l.strip() == "THE EMPEROR'S NEW CLOTHES")
    stories = [(t, clean(s)) for t, s in split(lines, titles, start)]
    write(os.path.join(dst, "andersen.txt"), stories, "Hans Christian Andersen")

    lines = body(os.path.join(src, "2591-0.txt"))
    titles = contents(lines, "CONTENTS:", "THE GOLDEN BIRD")
    a = next(i for i, l in enumerate(lines) if l.strip() == "CONTENTS:")
    b = next(i for i in range(a + 2, len(lines)) if not lines[i].strip() and not lines[i + 1].strip())
    titles = [l.strip() for l in lines[a + 1:b] if l.strip() and not re.match(r"\s*\d+\.", l)]
    start = b
    stories = [(t, clean(s)) for t, s in split(lines, titles, start)]
    write(os.path.join(dst, "grimm.txt"), stories, "Jacob and Wilhelm Grimm")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
