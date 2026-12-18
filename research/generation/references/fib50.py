a, b = 1, 1
for _ in range(48):
    a, b = b, a + b
print(b)
