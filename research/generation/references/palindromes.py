print(sum(1 for n in range(1, 100000) if str(n) == str(n)[::-1]))
