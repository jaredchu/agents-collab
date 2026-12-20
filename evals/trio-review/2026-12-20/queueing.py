def schedule(jobs):
    result = sorted(jobs, key=lambda entry: entry[2])
    result.sort(key=lambda entry: entry[1], reverse=True)
    return result
