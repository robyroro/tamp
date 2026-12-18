def d(n):
    return sum(i for i in range(1, n) if n % i == 0)
dd = [0] + [d(n) for n in range(1, 10000)]
print(sum(a for a in range(1, 10000) if dd[a] != a and dd[a] < 20000 and (d(dd[a]) if dd[a] >= 10000 else dd[dd[a]]) == a))
