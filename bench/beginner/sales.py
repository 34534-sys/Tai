lines = []
cities = ["bangkok", "chiang mai", "phuket", "khon kaen"]
for i in range(40000): lines.append(cities[i % 4] + "," + str(i % 97) + "," + str(float(i % 50) + 0.5))
total = {}
for line in lines:
    parts = line.split(",")
    money = int(parts[1]) * float(parts[2])
    if parts[0] in total: total[parts[0]] = total[parts[0]] + money
    else: total[parts[0]] = money
for city in cities: print(city, f"{total[city]:.2f}")
