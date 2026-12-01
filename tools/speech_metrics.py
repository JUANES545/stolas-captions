"""Summarize file-replay output. No audio, transcripts or metrics leave the machine."""
import csv
import math
import re
import statistics
import sys
from collections import defaultdict


def words(text):
    return re.findall(r"\w+", text.casefold())


def edits(ref, hyp):
    # Each cell tracks edit distance and deletions along an optimal alignment.
    row = [(i, 0) for i in range(len(hyp) + 1)]
    for i, word in enumerate(ref, 1):
        nxt = [(i, i)]
        for j, candidate in enumerate(hyp, 1):
            d, k = row[j - 1]
            delete, missing = row[j]
            insert, unchanged = nxt[-1]
            nxt.append(min((d + (word != candidate), k), (delete + 1, missing + 1),
                           (insert + 1, unchanged)))
        row = nxt
    return row[-1]


groups = defaultdict(list)
with open(sys.argv[1], encoding="utf-8-sig", newline="") as stream:
    for mode, name, reference, text, first, final, decode, drafts, lang in csv.reader(stream, delimiter="\t"):
        groups[mode].append((name, words(reference), words(text), first, float(final), int(drafts)))
for mode, rows in groups.items():
    voice = [r for r in rows if r[1]]
    sounds = [r for r in rows if not r[1]]
    errors = [edits(ref, text) for _, ref, text, *_ in voice]
    denominator = sum(len(r[1]) for r in voice)
    print(f"{mode}: {sum(e for e, _ in errors)}/{denominator} word errors; "
          f"{sum(d for _, d in errors)} omitted; "
          f"{sum(len(r[2]) for r in sounds)} false final words, {sum(r[5] for r in sounds)} draft words; "
          f"{sum(bool(r[3]) for r in voice)}/{len(voice)} first words matched")
    for name, values in [("first", sorted(float(r[3]) for r in voice if r[3])),
                         ("final", sorted(r[4] for r in voice))]:
        if values:
            print(f"  {name} median {statistics.median(values):.0f} ms; p95 "
                  f"{values[math.ceil(0.95 * len(values)) - 1]:.0f} ms")
