def balanced(text):
    pairs = {")": "(", "]": "[", "}": "{"}
    stack = []
    for i in range(len(text)):
        c = text[i]
        if c == "(" or c == "[" or c == "{": stack.append(c)
        elif c in pairs:
            if len(stack) == 0: return False
            if stack[len(stack) - 1] != pairs[c]: return False
            stack.pop()
    return len(stack) == 0
good = 0
for i in range(4000):
    if balanced("{[(a + b) * (c - d)] / {x: [1, 2, (3)]}}"): good += 1
    if balanced("{[(a + b) * (c - d]) / {x: [1, 2, (3)]}}"): good += 1
print(good)
