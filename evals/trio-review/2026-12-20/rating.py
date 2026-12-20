def price(row, grams):
    excess = max(0, grams - 1000)
    units = (excess + 499) // 500
    return row['base'] + row['step'] * units
