s = [True] * 10000
s[0] = s[1] = False
for i in range(2, 100):
    if s[i]:
        for j in range(i*i, 10000, i):
            s[j] = False
print(sum(1 for p in range(2, 9998) if s[p] and s[p + 2]))
