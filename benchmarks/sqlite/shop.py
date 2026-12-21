import sqlite3, sys, time
db = sqlite3.connect(sys.argv[1])
db.execute("CREATE TABLE items (id INTEGER PRIMARY KEY, amount INTEGER)")
rows = [(i,i%1000) for i in range(50000)]
start = time.perf_counter()
with db:
    db.executemany("INSERT INTO items VALUES (?, ?)",rows)
mid = time.perf_counter()
items = db.execute("SELECT id,amount FROM items ORDER BY id").fetchall()
total = sum(x[1] for x in items)
end = time.perf_counter()
print((mid-start)*1000,(end-mid)*1000,len(items),total)
db.close()
