n = 100
a = []
b = []
for i in range(n * n):
    a.append(float(i % 7))
    b.append(float(i % 5))
c = []
for i in range(n):
    for j in range(n):
        s = 0.0
        for k in range(n): s += a[i * n + k] * b[k * n + j]
        c.append(s)
print(c[0], c[5050], c[9999])
