xs = []
seed = 7
for i in range(1500):
    seed = (seed * 1103515245 + 12345) % 2147483648
    xs.append(seed % 100000)
for i in range(len(xs)):
    for j in range(len(xs) - 1 - i):
        if xs[j] > xs[j + 1]:
            t = xs[j]
            xs[j] = xs[j + 1]
            xs[j + 1] = t
print(xs[0], xs[749], xs[1499])
