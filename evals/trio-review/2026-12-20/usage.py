from math import ceil

def bill(seconds, rate):
    minutes = ceil(seconds / 60)
    return minutes * rate
