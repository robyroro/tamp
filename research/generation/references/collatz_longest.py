def steps(n):
    c = 0
    while n != 1:
        n = n // 2 if n % 2 == 0 else 3 * n + 1
        c += 1
    return c
best, arg = -1, 0
for n in range(1, 10000):
    s = steps(n)
    if s > best:
        best, arg = s, n
print(arg)
print(best)
