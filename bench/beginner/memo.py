seen = {}
longest = 0
start = 0
for i in range(1, 30000):
    n = i
    steps = 0
    while n != 1:
        if n < i: steps += seen[str(n)]; break
        if n % 2 == 0: n = n // 2
        else: n = 3 * n + 1
        steps += 1
    seen[str(i)] = steps
    if steps > longest: longest = steps; start = i
print(start, longest)
