class Particle:
    def __init__(self, x, y, vx, vy): self.x = x; self.y = y; self.vx = vx; self.vy = vy
all = []
for i in range(500): all.append(Particle(float(i), 0.0, 1.0, float(i % 10)))
for step in range(200):
    for i in range(len(all)):
        p = all[i]
        vy = p.vy - 0.1
        y = p.y + vy * 0.1
        if y < 0.0: y = 0.0; vy = 0.0 - vy * 0.9
        all[i] = Particle(p.x + p.vx * 0.1, y, p.vx, vy)
total = 0.0
for p in all: total += p.x + p.y
print(f"{total:.6f}")
