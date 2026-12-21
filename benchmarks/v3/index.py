a = [2, 4, 6, 8]
s = 0
for i in range(500000):
    s += a[i % 4]
print(s)
