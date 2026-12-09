"""Score independent file-only decoder receipts. Keep accents and genuine repetitions."""
import csv
import re
import statistics
import sys
import unicodedata
from pathlib import Path


def tokens(s):
    return re.findall(r"\w+", unicodedata.normalize("NFC", s).casefold())


def distance(a, b):
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        nxt = [i]
        for j, y in enumerate(b, 1):
            nxt.append(min(row[j] + 1, nxt[-1] + 1, row[j - 1] + (x != y)))
        row = nxt
    return row[-1]


for filename in sys.argv[1:]:
    print(Path(filename).name)
    with open(filename, encoding="utf8", newline="") as stream:
        rows = list(csv.reader(stream, delimiter="\t"))
    for scenario in dict.fromkeys(r[0] for r in rows):
        routes = []
        for route in ("panel", "shortcut"):
            selected = [r for r in rows if r[0] == scenario and r[2] == route]
            assert selected
            routes.append({r[1]: r[4] for r in selected})
            errors = sum(distance(tokens(r[3]), tokens(r[4])) for r in selected)
            words = sum(len(tokens(r[3])) for r in selected)
            first = [int(r[5]) for r in selected if int(r[5]) >= 0]
            head = [int(r[8]) for r in selected if len(r)>8 and int(r[8])>=0]
            tail = [int(r[6]) for r in selected if int(r[5]) >= 0]
            voiced=[(tokens(r[3]),tokens(r[4])) for r in selected if tokens(r[3])]
            print(scenario, route, f"errors={errors}/{words}", f"WER={100*errors/words:.1f}%",
                  f"exact_display={sum(r[3]==r[4] for r in selected)}/{len(selected)}",
                  f"first_word={sum(bool(b) and a[0]==b[0] for a,b in voiced)}/{len(voiced)}",
                  f"last_word={sum(bool(b) and a[-1]==b[-1] for a,b in voiced)}/{len(voiced)}",
                  f"first_confirmed_ms={statistics.median(first)} tail_ms={statistics.median(tail)} n={len(first)}")
            if head:
                print("first correct first word (draft or final):",statistics.median(head),"ms n=",len(head))
        print("word agreement",sum(tokens(s)==tokens(routes[1][k]) for k,s in routes[0].items()),"/",len(routes[0]))
