n = 64
board = []
for i in range(n * n): board.append(1 if i * 7 % 11 < 4 else 0)
for step in range(50):
    next = []
    for y in range(n):
        for x in range(n):
            around = 0
            for dy in range(3):
                for dx in range(3):
                    if dx != 1 or dy != 1: around += board[(y + dy + n - 1) % n * n + (x + dx + n - 1) % n]
            next.append(1 if around == 3 or (around == 2 and board[y * n + x] == 1) else 0)
    board = next
print(sum(board))
