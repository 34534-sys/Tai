letters = "abcdefghijklmnopqrstuvwxyz"
shift = {}
for i in range(26): shift[letters[i]] = letters[(i + 3) % 26]
text = "the quick brown fox jumps over the lazy dog"
out = ""
for round in range(3000):
    out = ""
    for i in range(len(text)):
        c = text[i]
        if c in shift: out += shift[c]
        else: out += c
print(out)
