# Lint rules

[Configure rules](configuration.md#linting) by exact name. `recommended` includes correctness rules; `all` includes both groups. **fix** marks automatic corrections (`instar lint --fix --preview` to inspect).

PascalCase rules follow Luau. `DeprecatedApi`, `FormatString`, and `TableOperations` cover only cases detectable without type inference.

Suppress the next statement, a region, or the whole file. Separate names with commas or spaces; omit them for all rules.

```luau
-- instar-lint ignore unused_variable
local unused = 1

-- instar-lint off must_use
math.floor(1)
-- instar-lint on

-- instar-lint ignore all global_usage
```

## Correctness

Enabled by default.

| Rule                                    | Reports                                                                     |
| --------------------------------------- | --------------------------------------------------------------------------- |
| `bad_string_escape`                     | Unknown string escapes.                                                     |
| `compare_nan`                           | `==` or `~=` with NaN, even against itself.                                 |
| `constant_condition`                    | Conditions that always succeed or always fail.                              |
| `constant_table_comparison`             | `t == {}` tests identity, not emptiness.                                    |
| `length_as_condition`                   | `#t` as a condition; zero is truthy.                                        |
| `zero_step_loop`                        | Numeric `for` with a zero step.                                             |
| `divide_by_zero`                        | Division or modulo by literal zero.                                         |
| `empty_if`                              | Empty conditional branches.                                                 |
| `empty_loop`                            | Empty loop bodies.                                                          |
| `if_same_then_else`                     | Identical branch bodies.                                                    |
| `mixed_table`                           | Mixed list entries and keyed fields.                                        |
| `almost_swapped`                        | `a = b; b = a` instead of a swap.                                           |
| `must_use`                              | Discarded results of pure calls like `math.floor`.                          |
| `self_assignment`                       | Redundant assignments like `x = x`. **fix**                                 |
| `ignored_pcall_result`                  | Unchecked `pcall` or `xpcall` success flags.                                |
| `unscoped_variables`                    | Assignments to undeclared globals.                                          |
| `roblox_incorrect_color3_new_bounds`    | `Color3.new` components outside 0–1.                                        |
| `roblox_manual_fromscale_or_fromoffset` | Zero offsets (`fromScale`) or zero scales (`fromOffset`).                   |
| `roblox_prefer_get_players`             | `Players:GetChildren()` can include non-players.                            |
| `roblox_suspicious_udim2_new`           | Two numbers set X scale and offset, not X and Y.                            |
| `unused_variable`                       | Unread, unexported bindings outside `ignore_pattern`.                       |
| `restricted_globals`                    | Access to globals listed in `names`.                                        |
| `restricted_module_paths`               | String imports listed in `paths`.                                           |
| `UnknownGlobal`                         | Reads of undeclared, unassigned globals.                                    |
| `GlobalUsedAsLocal`                     | Globals confined to one function.                                           |
| `LocalShadow`                           | Names hiding locals or referenced globals.                                  |
| `SameLineStatement`                     | Consecutive statements starting on one line.                                |
| `MultiLineStatement`                    | Continuations not indented past the statement start.                        |
| `BuiltinGlobalWrite`                    | Writes to declared globals.                                                 |
| `PlaceholderRead`                       | Reads of the `_` placeholder.                                               |
| `UnreachableCode`                       | Statements after `return`, `break`, `continue`, or `error`.                 |
| `UnknownType`                           | Unknown names compared with `type` or `typeof`.                             |
| `ForRange`                              | Suspicious loop bounds, direction, or indexing.                             |
| `UnbalancedAssignment`                  | Mismatched value and binding counts.                                        |
| `ImplicitReturn`                        | Mixed explicit and implicit returns in strict mode.                         |
| `TableLiteral`                          | Duplicate table keys or indices.                                            |
| `UninitializedLocal`                    | Locals read but never assigned.                                             |
| `DuplicateFunction`                     | Duplicate function definitions in one block.                                |
| `DuplicateCondition`                    | Repeated conditions in `if`, `and`, or `or` chains.                         |
| `DuplicateLocal`                        | Names repeated in one declaration.                                          |
| `MisleadingAndOr`                       | `a and b or c` with `b` equal to `nil` or `false`.                          |
| `IntegerParsing`                        | Numeric literals outside representable precision or range.                  |
| `ComparisonPrecedence`                  | `not a == b` and other misleading comparisons.                              |
| `CommentDirective`                      | Invalid, repeated, or misplaced `--!` directives.                           |
| `RedundantNativeAttribute`              | `@native` in a `--!native` module.                                          |
| `FormatString`                          | Invalid format, pack, pattern, replacement, or date strings.                |
| `TableOperations`                       | Off-by-one positions or a shared table in `table.create`.                   |
| `DeprecatedApi`                         | Deprecated table APIs, numeric `getfenv`/`setfenv`, or `@deprecated` calls. |

## Recommended

| Rule                     | Reports                                                 |
| ------------------------ | ------------------------------------------------------- |
| `non_const_require`      | `require` without one known path or instance.           |
| `type_check_inside_call` | `type(x == 'number')` instead of `type(x) == 'number'`. |
| `prefer_const`           | Locals never reassigned, even if their contents change. |

## All

The three Luau unused-name rules skip `_` prefixes. `unused_variable` offers a configurable ignore pattern and optional parameter and loop checks.

| Rule                       | Reports                                                     |
| -------------------------- | ----------------------------------------------------------- |
| `and_or_conditional`       | `and`/`or` in place of an `if` expression.                  |
| `collapsible_if`           | Nested branches that can share one condition.               |
| `else_after_return`        | `else` after all earlier branches return.                   |
| `negated_condition`        | Negated conditions with swappable branches.                 |
| `parenthesized_conditions` | Unnecessary parentheses around conditions. **fix**          |
| `if_expression_assignment` | Branches assigning the same local.                          |
| `global_usage`             | All global reads and writes.                                |
| `loop_invariant_call`      | Repeated math calls with fixed inputs, like `math.sqrt(2)`. |
| `manual_table_clone`       | Entry-copying loops replaceable by `table.clone`.           |
| `string_concat_in_loop`    | Repeated copying of a growing string.                       |
| `LocalUnused`              | Unused locals other than functions and imports.             |
| `FunctionUnused`           | Functions never referenced in their module.                 |
| `ImportUnused`             | Unused bindings from a single `require`.                    |
