# Lint rules

Rules in **PascalCase** follow Luau's linter of the same name. Rules marked **fix** have safe fixes applied by `instar lint --fix`. See [configuration](configuration.md#linting) to select rules.

Silence rules in source with comments. Omit the rule names to silence every rule:

```luau
-- instar-lint ignore unused_variable
local unused = 1

-- instar-lint off must_use
math.floor(1)
-- instar-lint on

-- instar-lint ignore all global_usage
```

`ignore` covers the next statement, `off` and `on` cover a region, and `ignore all` covers the file.

## Correctness

Enabled by default.

| Rule                                    | Reports                                                                                                         |
| --------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| `bad_string_escape`                     | Unrecognized escape sequences in strings.                                                                       |
| `compare_nan`                           | Comparisons with NaN, which have a fixed result.                                                                |
| `constant_condition`                    | Conditions with a fixed truth value.                                                                            |
| `constant_table_comparison`             | Comparisons against fresh tables, which compare by identity.                                                    |
| `length_as_condition`                   | `#t` used as a condition; zero is truthy.                                                                       |
| `zero_step_loop`                        | Numeric loops with a zero step.                                                                                 |
| `divide_by_zero`                        | Division or modulo by a literal zero.                                                                           |
| `empty_if`                              | Empty conditional branches.                                                                                     |
| `empty_loop`                            | Empty loop bodies.                                                                                              |
| `if_same_then_else`                     | Conditional branches with identical bodies.                                                                     |
| `mixed_table`                           | Tables mixing positional and keyed entries.                                                                     |
| `almost_swapped`                        | `a = b; b = a`, which overwrites instead of swapping.                                                           |
| `must_use`                              | Discarded results of pure library calls such as `math.floor`.                                                   |
| `self_assignment`                       | Assignments that leave a value unchanged. **fix**                                                               |
| `ignored_pcall_result`                  | Discarded `pcall`/`xpcall` results.                                                                             |
| `unscoped_variables`                    | Assignments to undeclared globals.                                                                              |
| `roblox_incorrect_color3_new_bounds`    | `Color3.new` arguments outside 0 to 1.                                                                          |
| `roblox_manual_fromscale_or_fromoffset` | `UDim2.new` calls that should be `fromScale` or `fromOffset`.                                                   |
| `roblox_prefer_get_players`             | `GetChildren` on the `Players` service.                                                                         |
| `roblox_suspicious_udim2_new`           | `UDim2.new` with two arguments.                                                                                 |
| `unused_variable`                       | Bindings that are never read. Parameters and loop variables are opt-in.                                         |
| `restricted_globals`                    | Globals you configure as restricted.                                                                            |
| `restricted_module_paths`               | `require` paths you configure as restricted.                                                                    |
| `UnknownGlobal`                         | Reads of globals that are neither declared nor assigned.                                                        |
| `GlobalUsedAsLocal`                     | Globals used only inside one function.                                                                          |
| `LocalShadow`                           | Bindings that shadow a local or a referenced global.                                                            |
| `SameLineStatement`                     | Statements that start on the same line as the previous one.                                                     |
| `MultiLineStatement`                    | Statement continuations not indented past the statement start.                                                  |
| `BuiltinGlobalWrite`                    | Assignments to declared globals.                                                                                |
| `PlaceholderRead`                       | Reads of the `_` placeholder.                                                                                   |
| `UnreachableCode`                       | Statements after `return`, `break`, `continue`, or `error`.                                                     |
| `UnknownType`                           | Unknown type names compared with `type` or `typeof`.                                                            |
| `ForRange`                              | Numeric loops whose bounds never iterate or miss the end value.                                                 |
| `UnbalancedAssignment`                  | Assignments with different numbers of values and bindings.                                                      |
| `ImplicitReturn`                        | Functions that can fall off the end after returning a value. Strict mode only.                                  |
| `TableLiteral`                          | Duplicate table fields and indices.                                                                             |
| `UninitializedLocal`                    | Locals that are read but never assigned.                                                                        |
| `DuplicateFunction`                     | Functions defined twice in one block.                                                                           |
| `DuplicateCondition`                    | Conditions repeated in an `if` chain or `and`/`or` chain.                                                       |
| `DuplicateLocal`                        | Names declared twice in one statement.                                                                          |
| `MisleadingAndOr`                       | `a and b or c` where `b` is `nil` or `false`.                                                                   |
| `IntegerParsing`                        | Number literals that exceed their precision or range.                                                           |
| `ComparisonPrecedence`                  | Comparisons whose precedence may mislead, such as `not a == b`.                                                 |
| `CommentDirective`                      | Unknown, duplicated, or misplaced `--!` directives.                                                             |
| `RedundantNativeAttribute`              | `@native` in a module with `--!native`.                                                                         |
| `FormatString`                          | Invalid literal formats in `string.format`, `string.pack`, string patterns, and `os.date`.                      |
| `TableOperations`                       | Off-by-one `table.insert`, `table.remove`, and `table.move` positions, and `table.create` with a table literal. |
| `DeprecatedApi`                         | `table.getn`, `table.foreach`, `getfenv`/`setfenv` with a level, and functions marked `@deprecated`.            |

## Recommended

Added by the `"recommended"` preset.

| Rule                     | Reports                                                 |
| ------------------------ | ------------------------------------------------------- |
| `non_const_require`      | `require` calls whose argument is not statically known. |
| `type_check_inside_call` | Comparisons passed to `type` or `typeof`.               |
| `prefer_const`           | Locals never reassigned that could be `const`.          |

## All

Added by the `"all"` preset.

| Rule                       | Reports                                           |
| -------------------------- | ------------------------------------------------- |
| `and_or_conditional`       | `and`/`or` expressions used as conditionals.      |
| `collapsible_if`           | Nested single-branch conditionals that can merge. |
| `else_after_return`        | `else` branches after branches that return.       |
| `negated_condition`        | Negated conditions with an `else` branch.         |
| `parenthesized_conditions` | Unneeded parentheses around conditions. **fix**   |
| `if_expression_assignment` | Branches that assign the same binding.            |
| `global_usage`             | Every global access.                              |
| `loop_invariant_call`      | Numeric calls with loop-invariant arguments.      |
| `manual_table_clone`       | Loops that copy a table.                          |
| `string_concat_in_loop`    | String concatenation inside loops.                |
| `LocalUnused`              | Local bindings that are never used.               |
| `FunctionUnused`           | Functions that are never used.                    |
| `ImportUnused`             | `require` bindings that are never used.           |
