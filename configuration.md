# Configuration

`instar.toml` applies to the CLI and language server. [LSP settings](#lsp-settings) apply only to the editor. Unknown fields are errors.

## Loading and precedence

Later settings win. Tables merge by key; arrays replace. Relative paths and patterns start at the defining file's directory.

1. Defaults.
2. `.luaurc` or `.config.luau` (mode, globals, aliases). Use only one per directory.
3. `instar.toml` files, outermost first.
4. Command-line overrides.

Invalid `instar.toml` stops the CLI. The server reports errors on that file and keeps its last valid settings, falling back to inherited settings until you save a correction.

### Command-line overrides

- Repeat `--configuration PATH` to replace `instar.toml` discovery with ordered files. Native Luau settings still load.
- Repeat `--set FIELD=JSON` to override individual fields in order. Paths use the project root (`--root`).
- `--include`, `--exclude`, `check --mode`, and `lint --rule` override `--set` for that command. `--rule` runs only the named rules.

```sh
instar format --set format.width=100 --preview
```

## File selection

| Field     | Type         | Default | Meaning                                                  |
| --------- | ------------ | ------- | -------------------------------------------------------- |
| `include` | String array | Omitted | Select all sources if omitted. `[]` selects none.        |
| `exclude` | String array | Omitted | Remove matching paths. `[]` clears inherited exclusions. |

`[check]`, `[format]`, `[lint]`, and `[index]` can override either field independently. The index supplies workspace symbols and automatic imports.

- Patterns use gitignore syntax. `!` removes matches from `include` and restores them in `exclude` unless a parent remains excluded. An all-negative `include` starts with every file.
- Traversal includes hidden and gitignored `.luau` and `.lua` files and skips directory symlinks.
- CLI globs narrow the search first. Explicit files bypass selection except for indexing.

## Automatic imports

`[import]`

| Field     | Type                       | Default | Meaning                                                       |
| --------- | -------------------------- | ------- | ------------------------------------------------------------- |
| `roots`   | String array               | `[]`    | Dependency directory globs for [member suggestions](#import). |
| `include` | Array of strings or tables | `[]`    | Allow only matching suggestions. `[]` allows all.             |
| `exclude` | Array of strings or tables | `[]`    | Hide matches even when explicitly included.                   |

Each `include` or `exclude` entry is a module path glob or a table with one or more selectors. All supplied selectors must match.

| Selector | Matches                              |
| -------- | ------------------------------------ |
| `module` | Module path glob.                    |
| `name`   | Exact, case-sensitive name.          |
| `kind`   | `"module"`, `"member"`, or `"type"`. |

```toml
[import]
roots = ["places/*/packages"]
exclude = ["src/internal/**", { module = "src/log.luau", name = "debug", kind = "member" }]
```

Within dependency roots, `.` and `_` prefixes mark private directories. A directory with `init.luau` or `init.lua` exposes only that entry point to outside callers.

## Type checking

`[check]`

| Field  | Type   | Default       | Meaning                                                |
| ------ | ------ | ------------- | ------------------------------------------------------ |
| `mode` | String | `"nonstrict"` | A file directive such as `--!strict` takes precedence. |

| Mode          | Behavior                             |
| ------------- | ------------------------------------ |
| `"nonstrict"` | Allows `any` for unannotated values. |
| `"strict"`    | Checks uses against inferred types.  |
| `"nocheck"`   | Reports syntax errors only.          |

## Formatting

`[format]`

| Field           | Type             | Default           | Meaning                                                     |
| --------------- | ---------------- | ----------------- | ----------------------------------------------------------- |
| `width`         | Positive integer | `120`             | Target line length in columns.                              |
| `indent_style`  | String           | `"tabs"`          | `"tabs"` or `"spaces"`.                                     |
| `indent_width`  | Positive integer | `4`               | Columns per tab or spaces per indentation level.            |
| `line_ending`   | String           | `"lf"`            | `"lf"` or `"crlf"`.                                         |
| `quote_style`   | String           | `"prefer_double"` | Delimiters for quoted strings; see below.                   |
| `final_newline` | Boolean          | `true`            | End the file with a newline when formatting the whole file. |

| Quote style       | Behavior                                              |
| ----------------- | ----------------------------------------------------- |
| `"prefer_double"` | Use double quotes unless single quotes avoid escapes. |
| `"prefer_single"` | Use single quotes unless double quotes avoid escapes. |
| `"double"`        | Force double quotes.                                  |
| `"single"`        | Force single quotes.                                  |
| `"preserve"`      | Keep existing delimiters.                             |

### `[format.require]`

| Field         | Type                       | Default                          | Meaning                                         |
| ------------- | -------------------------- | -------------------------------- | ----------------------------------------------- |
| `order`       | String                     | `"preserve"`                     | `"preserve"`, `"alphabetical"`, or `"grouped"`. |
| `groups`      | Array of strings or tables | `["alias", "relative", "other"]` | First match wins. Unmatched paths go last.      |
| `blank_lines` | String                     | `"between_groups"`               | `"between_groups"` or `"none"`.                 |

Services, modules, and members form separate blocks. `"preserve"` keeps order within each block. `"alphabetical"` sorts by path; `"grouped"` sorts by group, then path. Members use their module's path.

| Group        | Matches                            |
| ------------ | ---------------------------------- |
| `"alias"`    | Paths starting with `@`.           |
| `"relative"` | Paths starting with `./` or `../`. |
| `"other"`    | All remaining paths.               |

Custom groups need a unique nonblank name outside these reserved names and at least one nonblank path glob.

```toml
[format.require]
order = "grouped"
groups = [{ name = "packages", patterns = ["@packages/**"] }, "alias", "relative", "other"]
```

## Linting

`[lint]`

| Field     | Type         | Default | Meaning                                                   |
| --------- | ------------ | ------- | --------------------------------------------------------- |
| `presets` | String array | `[]`    | Last preset wins. `[]` selects correctness rules.         |
| `rules`   | Table        | `{}`    | Overrides by exact, case-sensitive [rule name](rules.md). |

| Preset          | Enabled rules                  |
| --------------- | ------------------------------ |
| `"correctness"` | Correctness only.              |
| `"recommended"` | Correctness and recommended.   |
| `"all"`         | Every rule.                    |
| `"none"`        | Only explicitly enabled rules. |

### `[lint.rules.NAME]`

| Field      | Type    | Default          | Meaning                                     |
| ---------- | ------- | ---------------- | ------------------------------------------- |
| `enabled`  | Boolean | Preset selection | Override the preset for this rule.          |
| `severity` | String  | `"warn"`         | `"error"`, `"warn"`, `"info"`, or `"hint"`. |
| `settings` | Table   | Rule defaults    | [Rule parameters](#rule-parameters).        |

A severity string enables the rule. Setting only `severity` in a table leaves `enabled` unchanged.

```toml
[lint]
presets = ["recommended"]

[lint.rules]
unused_variable = "error"
LocalShadow = { enabled = false }
```

### Rule parameters

`[lint.rules.NAME.settings]`

| Field        | Type   | Default  | Meaning                              |
| ------------ | ------ | -------- | ------------------------------------ |
| `rule`       | String | Required | Must match `NAME` exactly.           |
| `parameters` | Table  | `{}`     | Only the options below are accepted. |

| Rule                      | Parameter                   | Type    | Default | Meaning                                          |
| ------------------------- | --------------------------- | ------- | ------- | ------------------------------------------------ |
| `unused_variable`         | `parameters`                | Boolean | `false` | Check unused function parameters.                |
| `unused_variable`         | `loop_variables`            | Boolean | `false` | Check unused loop variables.                     |
| `unused_variable`         | `ignore_pattern`            | String  | `"^_"`  | Regular expression for names to skip.            |
| `prefer_const`            | `mutated_tables_stay_local` | Boolean | `false` | Keep mutated tables `local`.                     |
| `restricted_globals`      | `names`                     | Table   | `{}`    | Global names mapped to diagnostic reasons.       |
| `restricted_module_paths` | `paths`                     | Table   | `{}`    | Exact import paths mapped to diagnostic reasons. |

```toml
[lint.rules.unused_variable.settings]
rule = "unused_variable"

[lint.rules.unused_variable.settings.parameters]
parameters = true
loop_variables = true
ignore_pattern = "^(_|ignored)"

[lint.rules.restricted_globals.settings]
rule = "restricted_globals"
parameters.names.print = "Use the project logger."

[lint.rules.restricted_module_paths.settings]
rule = "restricted_module_paths"
parameters.paths."../internal" = "Use the public module."
```

Globals must match `[A-Za-z_][A-Za-z0-9_]*` and cannot be keywords. Paths must be nonempty and trimmed. Reasons cannot be blank. NUL is forbidden in all three.

## Module resolution

`[resolve]`

| Field        | Type             | Default | Meaning                                                          |
| ------------ | ---------------- | ------- | ---------------------------------------------------------------- |
| `aliases`    | Table of strings | `{}`    | Names mapped to directories, merged with Luau aliases.           |
| `sourcemaps` | Path array       | Omitted | Replace discovery with explicit maps. `[]` loads none from disk. |
| `generator`  | Table            | Omitted | Replace Rojo discovery; can supplement explicit maps.            |

Alias names are case-insensitive. Duplicates are errors.

### Sourcemap discovery

1. Instar runs `rojo sourcemap` for each `*.project.json`, skipping hidden, ignored, and globally excluded paths.
2. Without a generator, it looks for the nearest ancestor `sourcemap.json`. Paths in that map use its directory.

Paths inside explicit maps use the workspace root.

### `[resolve.generator]`

| Field     | Type         | Default | Meaning                                             |
| --------- | ------------ | ------- | --------------------------------------------------- |
| `command` | String       | `""`    | Executable name or path. Empty disables generation. |
| `args`    | String array | `[]`    | Arguments for both batch and watch modes.           |

An empty `command` still allows ancestor lookup when `sourcemaps` is omitted.

```toml
[resolve.generator]
command = "rojo"
args = ["sourcemap", "default.project.json", "--include-non-scripts", "--watch"]
```

Only use trusted configurations. Instar runs `command` from the defining directory or, for CLI overrides, the project root. Emit one JSON map per line on stdout. The CLI reads the first; `--watch` and the server keep reading updates.

## Environments

`[environment]`

| Field          | Type            | Default  | Meaning                                                                             |
| -------------- | --------------- | -------- | ----------------------------------------------------------------------------------- |
| `roblox`       | Boolean         | Omitted  | Infer from maps. `true` loads declarations without a map; `false` disables support. |
| `security`     | String          | `"none"` | Roblox API access by script type.                                                   |
| `globals`      | String array    | `[]`     | Extra declared names, replacing inherited globals.                                  |
| `capabilities` | Path            | Omitted  | JSON file replacing [class permissions](#custom-capabilities).                      |
| `groups`       | Array of tables | `[]`     | Custom declarations and documentation in load order.                                |

| Security profile | API access            |
| ---------------- | --------------------- |
| `"none"`         | Standard scripts.     |
| `"local"`        | Local scripts.        |
| `"plugin"`       | Studio plugins.       |
| `"roblox"`       | Roblox-internal APIs. |

### `[[environment.groups]]`

| Field           | Type       | Default  | Meaning                                      |
| --------------- | ---------- | -------- | -------------------------------------------- |
| `namespace`     | String     | Required | Symbol prefix matching `@[A-Za-z0-9_-]+`.    |
| `definitions`   | Path array | `[]`     | Luau declaration files in load order.        |
| `documentation` | Path array | `[]`     | JSON catalogs in load order. Later keys win. |

```toml
[[environment.groups]]
namespace = "@project"
definitions = ["types/project.d.luau"]
documentation = ["types/documentation.json"]
```

Use `/global/` for values and `/globaltype/` for types:

```json
{
  "@project/global/log": "Write a message to the project log.",
  "@project/globaltype/Level": { "documentation": "Minimum severity to log." }
}
```

### Custom capabilities

In the `environment.capabilities` file, only `properties` is optional (default `[]`).

```json
{
  "classes": [
    {
      "name": "Example",
      "service": false,
      "creatable": true,
      "properties": [{ "name": "Value", "read": true, "write": false }]
    }
  ]
}
```

## Luau flags

`[flags]` overrides bundled Luau defaults. Use registered names without `FFlag` or `FInt` prefixes and matching boolean or signed 32-bit integer values. All modules and workspaces in one process must agree.

## Configuration schema

Run `instar assets --associate tombi` or `instar assets --associate taplo` for the published schema. Generate the installed version's schema locally with `instar assets --generate schema --output assets`.

## LSP settings

```json
{
  "instar": {
    "diagnostic_scope": "workspace",
    "hints": { "parameter_names": false }
  }
}
```

- `initializationOptions` takes the inner object. `workspace/didChangeConfiguration` accepts either form.
- `workspace/configuration` requests `instar` per folder. Folder settings override notifications. A null response falls back to notifications; without either, existing settings remain.
- Each update replaces the object. Omitted fields reset to defaults. Invalid settings trigger a notification and leave the last valid settings or defaults in effect.

| Field                 | Type    | Default        | Meaning                                                          |
| --------------------- | ------- | -------------- | ---------------------------------------------------------------- |
| `diagnostic_scope`    | String  | `"open_files"` | `"workspace"` adds selected project files when a folder is open. |
| `completion_snippets` | Boolean | `true`         | Use snippets when supported by the client.                       |
| `import`              | Object  | See below      | [Automatic import suggestions](#import).                         |
| `hints`               | Object  | All enabled    | [Inline type and parameter hints](#hints).                       |

### `import`

| Field     | Type    | Default    | Meaning                                                      |
| --------- | ------- | ---------- | ------------------------------------------------------------ |
| `enabled` | Boolean | `true`     | Suggest missing imports in completions.                      |
| `require` | String  | `"string"` | `"string"` for paths or `"instance"` for Roblox expressions. |
| `binding` | String  | `"local"`  | Declare imported values with `"local"` or `"const"`.         |
| `members` | String  | `"all"`    | Which modules supply member suggestions.                     |

| `members`    | Eligible modules                                                   |
| ------------ | ------------------------------------------------------------------ |
| `"all"`      | All modules allowed by [import filters](#automatic-imports).       |
| `"project"`  | Modules outside dependency roots plus those already imported here. |
| `"imported"` | Only modules already imported in this file.                        |
| `"none"`     | No member suggestions.                                             |

### `hints`

| Field             | Type    | Default | Meaning                                                                 |
| ----------------- | ------- | ------- | ----------------------------------------------------------------------- |
| `variable_types`  | Boolean | `true`  | Show inferred types beside locals and parameters.                       |
| `parameter_names` | Boolean | `true`  | Label arguments at call sites.                                          |
| `return_types`    | Boolean | `true`  | Show inferred returns after parameter lists.                            |
| `hide_obvious`    | Boolean | `true`  | Skip types for literal initializers and labels matching argument names. |

Literal initializers: `nil`, booleans, numbers, and strings.
