from math import sqrt
class Point:
    def __init__(self, name, x, y): self.name = name; self.x = x; self.y = y
points = []
for i in range(600): points.append(Point("p" + str(i), float(i * 37 % 1009), float(i * 91 % 997)))
def between(a, b): return sqrt((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y))
best = 1000000.0
pair = ""
for i in range(len(points)):
    for j in range(i + 1, len(points)):
        d = between(points[i], points[j])
        if d < best: best = d; pair = points[i].name + " " + points[j].name
print(pair, f"{best:.6f}")
