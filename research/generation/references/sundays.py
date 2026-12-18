dow = 1  # 1 Jan 1900 is Monday (0 = Sunday)
count = 0
for y in range(1900, 2001):
    for m in range(12):
        if y >= 1901 and dow == 0:
            count += 1
        days = [31, 29 if (y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)) else 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m]
        dow = (dow + days) % 7
print(count)
