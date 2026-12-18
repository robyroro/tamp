s = [True] * 10000
s[0] = s[1] = False
for i in range(2, 100):
    if s[i]:
        for j in range(i*i, 10000, i):
            s[j] = False
print(sum(s))
