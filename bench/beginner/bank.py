class Account:
    def __init__(self, owner, balance):
        self.owner = owner
        self.balance = balance
def deposit(a, x): return Account(a.owner, a.balance + x)
def interest(a, rate): return Account(a.owner, a.balance * (1.0 + rate))
total = 0.0
for i in range(100000):
    a = Account("somchai", 100.0)
    a = deposit(a, float(i))
    a = interest(a, 0.05)
    if a.balance > 1000.0: total += a.balance
print(total)
