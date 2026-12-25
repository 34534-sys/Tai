def make(n, k):
    m = []
    for i in range(n):
        row = []
        for j in range(n): row.append(float((i * k + j) % 7))
        m.append(row)
    return m
n = 80
a = make(n, 3)
b = make(n, 5)
c = []
for i in range(n):
    row = []
    for j in range(n):
        s = 0.0
        for k in range(n): s += a[i][k] * b[k][j]
        row.append(s)
    c.append(row)
print(f"{c[0][0]:g} {c[40][40]:g} {c[79][79]:g}")
