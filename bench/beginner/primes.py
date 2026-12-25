count = 0
for n in range(2, 100000):
    i = 2
    ok = True
    while i * i <= n:
        if n % i == 0:
            ok = False
            break
        i += 1
    if ok: count += 1
print(count)
