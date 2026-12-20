def unique(rows, identity):
    seen = set()
    for row in rows:
        key = identity(row)
        if key not in seen:
            seen.add(key)
            yield row
