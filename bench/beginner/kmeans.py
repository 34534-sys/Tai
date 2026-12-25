xs = []
ys = []
for i in range(3000):
    xs.append(i * 37 % 101 / 10.0)
    ys.append(i * 53 % 97 / 10.0)
cx = [1.0, 5.0, 9.0, 3.0]
cy = [1.0, 5.0, 2.0, 8.0]
for round in range(20):
    sx = [0.0, 0.0, 0.0, 0.0]
    sy = [0.0, 0.0, 0.0, 0.0]
    count = [0, 0, 0, 0]
    for i in range(len(xs)):
        best = 0
        near = 1000000.0
        for c in range(4):
            dx = xs[i] - cx[c]
            dy = ys[i] - cy[c]
            d = dx * dx + dy * dy
            if d < near: near = d; best = c
        sx[best] += xs[i]
        sy[best] += ys[i]
        count[best] += 1
    for c in range(4):
        if count[c] > 0:
            cx[c] = sx[c] / count[c]
            cy[c] = sy[c] / count[c]
print(f"{cx[0]:.6f} {cy[3]:.6f}")
