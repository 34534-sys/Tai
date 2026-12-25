def distance(a, b):
    n = len(b)
    row = []
    for j in range(n + 1): row.append(j)
    for i in range(len(a)):
        before = row[0]
        row[0] = i + 1
        for j in range(n):
            old = row[j + 1]
            best = before
            if a[i] != b[j]: best = before + 1
            if row[j] + 1 < best: best = row[j] + 1
            if old + 1 < best: best = old + 1
            row[j + 1] = best
            before = old
    return row[n]
total = 0
for k in range(400): total += distance("the quick brown fox jumps", "a lazy dog slept over there")
print(total)
