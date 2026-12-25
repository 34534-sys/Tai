n = 20000
next = []
for i in range(n): next.append([(i * 7 + 1) % n, (i * 13 + 5) % n, (i + 1) % n])
total = 0
for source in range(5):
    dist = []
    for i in range(n): dist.append(-1)
    dist[source] = 0
    queue = [source]
    head = 0
    while head < len(queue):
        node = queue[head]
        head += 1
        for to in next[node]:
            if dist[to] < 0:
                dist[to] = dist[node] + 1
                queue.append(to)
    total += sum(dist)
print(total)
