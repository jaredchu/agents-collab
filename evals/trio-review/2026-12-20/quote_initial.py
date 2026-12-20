import json
from pathlib import Path
from rating import price


def load():
    data = Path(__file__).with_name('tariffs.json').read_text(encoding='utf-8')
    return {r['lane']: r for r in json.loads(data)}


CATALOG = load()


def quote(lanes, grams, deadline):
    options = []
    for lane in lanes:
        row = CATALOG[lane]
        if row['days'] >= deadline:
            continue
        options.append((lane, price(row, grams)))
    return min(options, key=lambda item: (item[1], item[0]), default=None)
