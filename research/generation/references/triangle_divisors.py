def ndiv(t):
    c, d = 0, 1
    while d * d <= t:
        if t % d == 0:
            c += 1 if d * d == t else 2
        d += 1
    return c
n, t = 1, 1
while ndiv(t) <= 100:
    n += 1
    t += n
print(t)
