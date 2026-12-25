people = []
for i in range(20000): people.append({"name": "p" + str(i), "age": i % 80, "city": "c" + str(i % 10), "score": float(i % 100)})
sums = {}
old = 0
for p in people:
    if p["age"] >= 60: old += 1
    c = p["city"]
    if c in sums: sums[c] = sums[c] + p["score"]
    else: sums[c] = p["score"]
best = ""
top = 0.0
for p in people:
    if p["score"] > top: top = p["score"]; best = p["name"]
print(old, f'{sums["c3"]:g}', best)
