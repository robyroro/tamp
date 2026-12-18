w = [12, 7, 11, 8, 9]
v = [24, 13, 23, 15, 16]
best = 0
for mask in range(32):
    tw = sum(w[i] for i in range(5) if mask >> i & 1)
    tv = sum(v[i] for i in range(5) if mask >> i & 1)
    if tw <= 26:
        best = max(best, tv)
print(best)
