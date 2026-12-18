a = [9, 4, 7, 1, 8, 2, 6, 3, 5, 0]
print(sum(1 for i in range(10) for j in range(i + 1, 10) if a[i] > a[j]))
