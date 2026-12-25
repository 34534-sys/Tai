def safe(cols, row, col):
    for r in range(row):
        c = cols[r]
        if c == col or abs(c - col) == row - r: return False
    return True
def place(cols, row, n):
    if row == n: return 1
    found = 0
    for col in range(n):
        if safe(cols, row, col):
            cols[row] = col
            found += place(cols, row + 1, n)
    return found
print(place([0] * 8, 0, 8))
