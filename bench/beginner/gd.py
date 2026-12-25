xs = []
ys = []
for i in range(1000):
    x = i / 1000.0
    xs.append(x)
    ys.append(3.0 * x + 2.0)
w = 0.0
b = 0.0
for epoch in range(300):
    gw = 0.0
    gb = 0.0
    for i in range(len(xs)):
        error = w * xs[i] + b - ys[i]
        gw += error * xs[i]
        gb += error
    w -= 0.5 * gw / len(xs)
    b -= 0.5 * gb / len(xs)
print(f"{w:.6f} {b:.6f}")
