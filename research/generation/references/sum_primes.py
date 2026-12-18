s = [True] * 2000
s[0] = s[1] = False
for i in range(2, 45):
    if s[i]:
        for j in range(i*i, 2000, i):
            s[j] = False
print(sum(i for i in range(2000) if s[i]))
