Tamp is a small compiled language. A program is a list of functions; it runs `fn main()`.

Common mistakes (Tamp looks like Rust but is not Rust):

- `let` locals cannot be assigned. A variable that changes is declared with `var`: `var i=0; i=i+1;`.
- There is no `let mut`, no `+=` or other compound assignment, no methods such as `.len()`, no `as` casts, no literal suffixes such as `1u64`, no `println!`. Write `var x=0;`, `x=x+1;`, `u64(x)`, `print(x);`.
- A name cannot be declared again while it is visible (no shadowing), and `_` cannot be declared: write `for k in 0..n`.
- Bit operators never mix with other operators without parentheses: write `(h*31)&255`, not `h*31&255`, and `(x>>4)+1`, not `x>>4+1`.

Functions: `fn name(a:i64,b:u8)->i64{...}`. The last expression of a block, without `;`, is its value. `return e;` returns early. Functions may call each other in any order and recurse.

Types: `i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 bool`, and fixed-size arrays `[T;N]` of those scalar types (no nested arrays). There are no strings, structs, references, slices, vectors or heap.

Variables: `let x=5;` is immutable, `var y:u64=0;` is mutable. Integer literals with no other type from context are `i64`; float literals are `f64`.

No implicit conversions, not even widening. Convert with the type name: `i64(x)`, `u64(x)`, `f64(n)`, `i32(f)`. Converting a value that does not fit stops the program.

Operators: `+ - * / %` (checked: overflow stops the program), `+% -% *%` (wrapping), `& | ^ << >>`, comparisons `== != < <= > >=`, logical `&& || !`. Both operands must have the same type.

Grouping: `* / % *%` bind tighter than `+ - +% -%`, and each level chains left to right: `a+b*c` is `a+(b*c)`, `a-b-c` is `(a-b)-c`. That is the only precedence. `&`, `|`, `^` and the shifts `<< >>` each form a group that does not mix with any other operator without parentheses: `(a&b)|c`, `(a<<2)+1`. Comparisons do not chain: `a<b<c` is an error. `&&` and `||` cannot be mixed without parentheses. Unary `-` and `!` and indexing bind tightest.

Control flow: `if c {..} else if d {..} else {..}` (also an expression: `let m=if a>b {a} else {b};`), `while c {..}`, `for i in 0..n {..}` (`n` excluded; `i` has the type of the bounds), `break;`, `continue;`. No parentheses are needed around conditions.

Arrays: `var a=[0;100];` (100 zeros), `let b=[3,1,2];`, `a[i]=a[i]+1;`, indices of any integer type, checked. Arrays are values: assigning copies. Functions may take arrays as parameters (read-only) but cannot return them. At most 65,536 bytes per array. The length is the `N` of the type; there is no `.len()`.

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
