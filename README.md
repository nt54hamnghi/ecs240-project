# Alpha and Alphalyzer

**Alpha** is a small interpreted programming language with integer and Boolean
values, lexically scoped variables, conditionals, loops, and functions.

**Alphalyzer** is Alpha’s static analyzer. It reports syntax errors and undefined
names, along with warnings for unused or duplicate declarations and loops without
a `break` targeting them. Diagnostics include source line numbers.

## Examples

Print a value.

```alpha
let answer = 42;

fun main() {
  println(answer);
}
```

Print `Hello, world!` from its ASCII codes.

```alpha
fun main() {
  println_ascii(72, 101, 108, 108, 111, 44, 32, 119, 111, 114, 108, 100, 33);
}
```

## Program structure

Every Alpha program must define a top-level `fun main()` with no parameters.
`main()` is the program’s entry point.

At the top level, Alpha allows only variable declarations (`let`) and function
declarations (`fun`). Statements such as assignments, loops, and standalone
function calls go inside a function body.

## Builtins

All four builtins accept zero or more arguments and write to standard output.
The ASCII builtins take integers and wrap each one modulo 128 to get a 7-bit
ASCII code.

| Builtin | Output |
| --- | --- |
| `print` | Prints values separated by single spaces. |
| `println` | Prints values separated by single spaces and adds one newline. |
| `print_ascii` | Prints the ASCII characters with no separator. |
| `println_ascii` | Prints the ASCII characters with no separator and adds one newline. |

## Analyzer examples

This example contains syntax errors in both branches of an `if` and in the
surrounding block. [Syntax errors example](examples/syntax/block_recovery.alpha)

```text
[line 2] SyntaxError: expected ';' (in 'let' statement)
[line 4] SyntaxError: expected identifier (in 'let' statement)
[line 5] SyntaxError: expected an expression, found ';' (in 'return' statement)
[line 7] SyntaxError: expected an expression, found '*' (in 'return' statement)
[line 9] SyntaxError: 'break' outside of a loop (in 'break' statement)
```

A variable declared inside an `if` block is out of scope after the block ends.
[Out-of-scope variable example](examples/undef/out_of_scope.alpha)

```text
[line 7] UndefinedVariable: unknown name 'n'
```

A `break` in an inner loop exits that loop, so Alphalyzer warns about the outer
loop. [Nested loop example](examples/warning/break_in_nested_loop.alpha)

```text
warning: [line 2] LoopWithoutBreak: loop has no 'break' targeting it
```

See the [examples directory](examples/) for more Alpha programs and diagnostics.

## CLI

With the compiled `alpha` binary on your `PATH`, use `run` to execute a
script or `check` to analyze it. Run these examples from the repository root.

```sh
alpha run examples/fibonacci.alpha
alpha check examples/syntax/block_recovery.alpha
alpha --help
```

Here is the complete help message:

```text
Usage: alpha <COMMAND>

Commands:
  run    Run an Alpha script [alias: r]
  check  Check an Alpha script for errors [alias: c]
  help   Print this message or the help of the given subcommand(s)

Options:
  -h, --help     Print help
  -V, --version  Print version
```

## Cool arts

### Christmas tree

`alpha run examples/ascii/christmas_tree.alpha`

```text
             /\
            <  >
             \/
             /\
            /  \
           /++++\
          /  ()  \
          /      \
         /~`~`~`~`\
        /  ()  ()  \
        /          \
       /*&*&*&*&*&*&\
      /  ()  ()  ()  \
      /              \
     /++++++++++++++++\
    /  ()  ()  ()  ()  \
    /                  \
   /~`~`~`~`~`~`~`~`~`~`\
  /  ()  ()  ()  ()  ()  \
  /*&*&*&*&*&*&*&*&*&*&*&\
 /                        \
/,.,.,.,.,.,.,.,.,.,.,.,.,.\
           |   |
          |`````|
          \_____/
```

### Ferris

`alpha run examples/ascii/ferris.alpha`

```text
    ___       __                                       __       ___
   /   \     /  \                                     /  \     /   \
  |     \___/    |                                   |    \___/     |
   \            /                                     \            /
    \          /                                       \          /
     '._    _.'           _~^~^~^~^~^~^~^~^~_           '._    _.'
        |  |         _.-'                     '-._         |  |
        \  '\___  .'                               '.  ___/'  /
         '-----./      ___                   ___      \.-----'
               /      /   \                 /   \      \
              |       | o |                 | o |       |
        ___/  |        \_/                   \_/        |  \___
      _.-'    |    ..          \       /          ..    |    '-._
    _/   ___/  \  :::           '-----'           :::  /  \___   \_
   /   _.-'     \  ''                             ''  /     '-._   \
     _/     ___/  '._                             _.'  \___     \_
    /     _.-'     '------------------------------'      '-._     \
        _/                                                   \_
       /                                                       \
```

### Shapes

`alpha run examples/ascii/shapes.alpha`

```text
********
********
********
********

*
**
***
****
*****

    *
   ***
  *****
 *******
*********

   *
  ***
 *****
*******
 *****
  ***
   *

########
#      #
#      #
########
```
