# Diagnostics

Status: schema version 1, experimental. Codes are stable once released;
field additions are compatible, while removals or meaning changes bump
`version`.

## Output modes

`tamp <command> --diagnostics=human` (default) writes readable reports to
stderr. `--diagnostics=json` writes JSON Lines to stderr: one object per
diagnostic, then exactly one summary object. Nothing else is written to stderr
in JSON mode, and program output never goes to stderr.

## Diagnostic object

```json
{"schema":"tamp.diagnostic","version":1,"code":"TAMP-E0401","severity":"error",
 "phase":"type","message":"expected `i64`, found `i32`","file":"x.tamp",
 "span":{"start":17,"end":18,"line":1,"column":18,"end_line":1,"end_column":19},
 "function":"f","expected":"i64","actual":"i32","notes":[],
 "suggestions":[{"message":"convert explicitly with `i64(...)`",
   "edits":[{"start":17,"end":17,"text":"i64("},{"start":18,"end":18,"text":")"}]}]}
```

(Shown wrapped; each object is emitted on a single line.)

| field | type | meaning |
|---|---|---|
| `schema` | string | always `tamp.diagnostic` |
| `version` | integer | schema version, currently 1 |
| `code` | string | stable code, `TAMP-E` + four digits |
| `severity` | string | `error` or `warning` |
| `phase` | string | `input`, `lex`, `parse`, `resolve`, `type`, `lower`, `verify`, `codegen`, `link`, `interpret` |
| `message` | string | one-line description |
| `file` | string | path as given on the command line |
| `span` | object, optional | byte range `[start, end)` and 1-based line/column of both ends; columns count bytes |
| `function` | string, optional | enclosing function |
| `expected`, `actual` | string, optional | types or counts involved in a mismatch |
| `notes` | array of string | additional facts |
| `suggestions` | array | machine-applicable repairs, see below |

Field order is fixed and output is deterministic for a given input and
compiler version.

### Suggestions

Each suggestion is a list of non-overlapping edits on the original source.
Applying all edits of one suggestion yields the suggested program. When a
diagnostic has more than one suggestion, they are **alternatives**: apply at
most one. The compiler never applies suggestions itself. A suggestion that
picks between meanings (for example, choosing how to group `a+b*c`) is always
offered next to its alternatives and never as the only option.

Edits are text-level suggestions, not guarantees. A suggested program can
still fail to compile for an unrelated reason.

## Summary object

```json
{"schema":"tamp.summary","version":1,"command":"check","status":"error","errors":1,"warnings":0}
```

## Exit codes of the `tamp` command

| code | meaning |
|---|---|
| 0 | success |
| 1 | the program has errors (any diagnostic of severity `error`) |
| 2 | invalid command-line usage, or the input file cannot be read |
| 3 | toolchain failure (no linker, linker error, cannot write output) |
| 4 | `tamp interp` stopped at a limit: instructions, call depth or memory (`TAMP-E0801`, `TAMP-E0802`, `TAMP-E0803`) |

`tamp run` and `tamp interp` exit with the program's own status when
compilation succeeds, so their exit codes overlap with the ones above; the
summary line tells them apart. See SPECIFICATION.md §6.6 and docs/cli.md.

## Codes

| code | name | phase | meaning |
|---|---|---|---|
| `TAMP-E0001` | `source_too_large` | input | source exceeds 8 MiB |
| `TAMP-E0002` | `source_not_utf8` | input | source is not valid UTF-8 |
| `TAMP-E0101` | `invalid_character` | lex | ASCII character that starts no token |
| `TAMP-E0102` | `non_ascii` | lex | non-ASCII character outside a comment |
| `TAMP-E0103` | `malformed_number` | lex | number with a suffix or malformed hex digits |
| `TAMP-E0104` | `leading_zero` | lex | decimal literal such as `012` |
| `TAMP-E0105` | `literal_too_large` | parse | integer literal above 2^64-1 |
| `TAMP-E0201` | `unexpected_token` | parse | token not allowed here |
| `TAMP-E0202` | `mixed_operators` | parse | operators of different groups combined without parentheses |
| `TAMP-E0203` | `chained_comparison` | parse | `a<b<c` |
| `TAMP-E0204` | `mixed_logical` | parse | `&&` and `||` combined without parentheses |
| `TAMP-E0205` | `nesting_too_deep` | parse | nesting above 128 levels |
| `TAMP-E0206` | `invalid_assign_target` | parse | left of `=` is not a name or indexed element |
| `TAMP-E0207` | `missing_semicolon` | parse | expression statement not followed by `;` or `}` |
| `TAMP-E0208` | `too_many_tokens` | input | more than 1,000,000 tokens |
| `TAMP-E0301` | `unknown_name` | resolve | name not declared in scope |
| `TAMP-E0302` | `duplicate_function` | resolve | two functions with one name |
| `TAMP-E0303` | `shadowed_name` | resolve | declaration reuses a visible local or a function name |
| `TAMP-E0304` | `reserved_name` | resolve | declaring a type name, `print` or `_` |
| `TAMP-E0305` | `unknown_function` | resolve | call to an undefined function |
| `TAMP-E0306` | `unknown_type` | resolve | unknown type name |
| `TAMP-E0309` | `loop_control_outside_loop` | resolve | `break` or `continue` outside a loop |
| `TAMP-E0401` | `type_mismatch` | type | value of the wrong type |
| `TAMP-E0402` | `literal_out_of_range` | type | literal does not fit its type |
| `TAMP-E0403` | `argument_count` | type | wrong number of arguments |
| `TAMP-E0404` | `invalid_operand` | type | operator not defined for the operand type |
| `TAMP-E0405` | `assign_to_immutable` | type | assignment to a `let`, parameter or `for` variable |
| `TAMP-E0406` | `unused_value` | type | non-unit value discarded (only call results may be) |
| `TAMP-E0407` | `invalid_conversion` | type | conversion to or from `bool` or an array |
| `TAMP-E0408` | `non_unit_statement` | type | block-like statement or loop body with a non-unit value |
| `TAMP-E0409` | `invalid_array_type` | type | non-scalar elements, zero length, or above 64 KiB |
| `TAMP-E0410` | `unsupported_array_use` | type | array use not supported in this version (array return types, assignment through non-locals) |
| `TAMP-E0411` | `unsupported_print_type` | type | `print` of an array or `()` |
| `TAMP-E0501` | `missing_main` | resolve | `build`, `run` or `interp` without `main` |
| `TAMP-E0502` | `invalid_main` | type | `main` with parameters or a return type other than `i32` |
| `TAMP-E0801` | `fuel_exhausted` | interpret | interpreter instruction budget exhausted |
| `TAMP-E0802` | `call_depth_exceeded` | interpret | interpreter call depth limit exceeded |
| `TAMP-E0803` | `memory_limit_exceeded` | interpret | the interpreter's memory budget for active frames was exceeded |
| `TAMP-E0901` | `linker_not_found` | link | no system linker found |
| `TAMP-E0902` | `linker_failed` | link | the system linker reported an error |
| `TAMP-E0903` | `output_io` | link | object or executable could not be written |
| `TAMP-E0904` | `unsupported_target` | codegen | host target not supported by the backend |
| `TAMP-E9901` | `ir_verification_failed` | verify | internal error: lowering produced invalid IR |
| `TAMP-E9902` | `codegen_failed` | codegen | internal error: the backend rejected the IR |
| `TAMP-E9903` | `range_proof_violated` | interpret | internal error: an overflow check removed by range analysis would have failed (exit 1) |

Codes `E99xx` indicate compiler bugs. Please report them with the input
program.
