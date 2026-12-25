text = "the quick brown fox jumps over the lazy dog and the cat sat on the mat"
counts = {}
for round in range(20000):
    for w in text.split(" "):
        if w in counts: counts[w] = counts[w] + 1
        else: counts[w] = 1
print("Dict{" + ", ".join(f"{k}: {counts[k]}" for k in sorted(counts)) + "}")
