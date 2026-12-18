Tamp is a small compiled language. A program is a list of functions; it runs `fn main()`.

Functions: `fn name(a:i64,b:u8)->i64{...}`. The last expression of a block, without `;`, is its value. `return e;` returns early. Functions may call each other in any order and recurse.

Types: `i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 bool`, and fixed-size arrays `[T;N]` of those scalar types (no nested arrays). There are no strings, structs, references, slices, vectors or heap.

Variables: `let x=5;` is immutable, `var y:u64=0;` is mutable. Integer literals with no other type from context are `i64`; float literals are `f64`. Names cannot be redeclared while the old one is in scope (no shadowing).

No implicit conversions, not even widening. Convert with the type name: `i64(x)`, `u64(x)`, `f64(n)`, `i32(f)`. Converting a value that does not fit stops the program.

Operators: `+ - * / %` (checked: overflow stops the program), `+% -% *%` (wrapping), `& | ^ << >>`, comparisons `== != < <= > >=`, logical `&& || !`. Both operands must have the same type.

Grouping rule: there is NO operator precedence between different operator groups. The groups are: additive `+ - +% -%`, multiplicative `* / % *%`, `&`, `|`, `^`, shifts `<< >>`. Mixing groups needs parentheses: write `a+(b*c)`, not `a+b*c`; write `(a*b)%m`, not `a*b%m`. One group chains left to right: `a-b+c`, `a*b/c`. Comparisons do not chain: `a<b<c` is an error. `&&` and `||` cannot be mixed without parentheses. Unary `-` and `!` and indexing bind tightest.

Control flow: `if c {..} else if d {..} else {..}` (also an expression: `let m=if a>b {a} else {b};`), `while c {..}`, `for i in 0..n {..}` (`n` excluded; `i` has the type of the bounds), `break;`, `continue;`. No parentheses are needed around conditions.

Arrays: `var a=[0;100];` (100 zeros), `let b=[3,1,2];`, `a[i]=a[i]+1;`, indices of any integer type, checked. Arrays are values: assigning copies. Functions may take arrays as parameters (read-only) but cannot return them. At most 65,536 bytes per array.

Output: `print(e);` prints one integer, float or bool and a newline. To print several values, call `print` several times.

Comments: `// ...` to the end of the line.

Example:

```tamp
// Sum of the even squares below 1000, and the count of terms.
fn square(n:i64)->i64{n*n}
fn main(){
  var sum=0;
  var count=0;
  var i=0;
  while square(i)<1000{
    if square(i)%2==0{sum=sum+square(i);count=count+1;}
    i=i+1;
  }
  print(sum);
  print(count);
}
```
