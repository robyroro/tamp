A = [[1,2,3],[4,5,6],[7,8,10]]
B = [[2,0,1],[1,3,0],[0,1,4]]
for i in range(3):
    for j in range(3):
        print(sum(A[i][k] * B[k][j] for k in range(3)))
