from operator import itemgetter
from collections import Counter
from feed import unique


def summary(rows):
    totals = Counter()
    for store, receipt, amount in unique(rows, itemgetter(1)):
        totals[store] += amount
    return dict(totals)
