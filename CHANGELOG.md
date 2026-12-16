# Changelog

## [0.3.0](https://github.com/instar-luau/instar/compare/v0.2.8...v0.3.0) - 2026-12-16

### Added

- **cli:** print check and lint findings as JSON with --json
- **release:** build arm64 Linux and Windows and add installers
- **server:** add call and type hierarchy
- **lint:** add FormatString, TableOperations, and DeprecatedApi
- **lsp:** classify library globals as namespaces
- update Luau to 0.750
- **lsp:** mark builtin references with the defaultLibrary token modifier

### Fixed

- **lint:** keep checking globals after writes to _G fields
- **assets:** authenticate Creator Docs requests with GITHUB_TOKEN
- recognize Roblox instance paths once for lint and analysis
- read string constants the way Luau does
- **lint:** match Luau's linter for Luau-named rules
- **lint:** bind classes the way Luau 0.748 declares them
- **lsp:** mark sourcemap-bound Roblox globals as builtin
- **lsp:** keep fold headers visible
- **lsp:** emit semantic tokens only for identifiers

### Other

- write predicates, conversions, and name matches one way
- **cli:** separate watch imports
- **deps:** update Rust dependencies
- **cli:** reuse one stderr terminal for progress updates
- **cli:** check terminal interactivity once per run
- **lint:** drop unused serialization from symbols
- **core:** share the byte-order mark offset
- cover guarded writes and rename with fixtures
- **server:** share reload dependencies across observations
- **server:** outline modules for workspace symbols without full analysis
- **server:** merge analysis observations without recomputing or cloning them
- **workspace:** reuse the canonical Rojo project path
- **lint:** validate restricted globals with the shared identifier check
- **lint:** name the unbound global check once
- **assets:** share the filesystem error constructor
- **lint:** drop the unreachable bare call argument case
- **workspace:** canonicalize existing paths without a prior stat
- **workspace:** read sources before checking their metadata
- **deps:** update vermis to 0.10.0
- compare Luau-named lints against luau-oracle
- **lint:** drop the retired integer literal suffix from IntegerParsing
- name predicates and read files one way outside Rust
- **bridge:** keep checked modules when analysis is interrupted
- **server:** limit workspace symbol results
- **lsp:** leave unset folding range fields to defaults
- **server:** reuse sources the analysis already read
- **server:** skip tearing down analysis state at shutdown

## [0.2.8](https://github.com/instar-luau/instar/compare/v0.2.7...v0.2.8) - 2026-12-08

### Added

- **require:** resolve aliases from DataModel .config modules

### Other

- **readme:** add logo header and badges

## [0.2.7](https://github.com/instar-luau/instar/compare/v0.2.6...v0.2.7) - 2026-12-03

### Added

- **import:** filter auto-import candidates by module, name, and kind

### Fixed

- **lsp:** resolve explicit method type arguments
- **format:** keep chained call parentheses attached
- **lsp:** use standard result import for lint findings
- **lsp:** skip lint code actions on syntax errors

### Other

- format resolution fixtures and changelog

## [0.2.6](https://github.com/instar-luau/instar/compare/v0.2.5...v0.2.6) - 2026-11-23

### Fixed

- **assets:** remove retired integer documentation

## [0.2.5](https://github.com/instar-luau/instar/compare/v0.2.4...v0.2.5) - 2026-11-23

### Added

- update Luau to 0.748
- **bridge:** infer QueryDescendants selector result types

### Fixed

- **lint:** resolve names inside type functions

### Other

- update Cargo.lock dependencies
- **deps:** update vermis to 0.9

## [0.2.4](https://github.com/instar-luau/instar/compare/v0.2.3...v0.2.4) - 2026-11-13

### Fixed

- **assets:** refine Roblox datatype contracts from runtime observations

## [0.2.3](https://github.com/instar-luau/instar/compare/v0.2.2...v0.2.3) - 2026-11-13

### Added

- **assets:** generate Roblox datatypes from Creator Docs

### Fixed

- **completion:** preserve deprecated Roblox member metadata
- **lint:** exempt exported bindings from unused diagnostics
- **completion:** filter invalid access styles and label callable members

## [0.2.2](https://github.com/instar-luau/instar/compare/v0.2.1...v0.2.2) - 2026-11-10

### Fixed

- **assets:** refresh Roblox declarations and metadata together
- **server:** preserve pending requests when sourcemap generation fails

## [0.2.1](https://github.com/instar-luau/instar/compare/v0.2.0...v0.2.1) - 2026-11-10

### Fixed

- **format:** wrap parameters before compact return types
- **format:** preserve spacing before generic function types

## [0.2.0](https://github.com/instar-luau/instar/compare/v0.1.14...v0.2.0) - 2026-11-09

### Added

- **server:** [**breaking**] add scoped member and type auto-imports
- **format:** [**breaking**] group and insert module member imports

## [0.1.14](https://github.com/instar-luau/instar/compare/v0.1.13...v0.1.14) - 2026-11-01

### Added

- update Luau to 0.745

### Other

- update Cargo.lock dependencies

## [0.1.13](https://github.com/instar-luau/instar/compare/v0.1.12...v0.1.13) - 2026-10-31

### Fixed

- **core:** preserve closing lines in folding ranges
- **server:** publish only resolved document links
- **server:** refresh document links after dependency changes
- **server:** separate hover signatures from documentation

### Other

- showcase Instar workflows and benefits

## [0.1.12](https://github.com/instar-luau/instar/compare/v0.1.11...v0.1.12) - 2026-10-27

### Added

- **cli:** show whitespace in terminal previews
- **cli:** highlight source snippets and preview changes

### Other

- **server:** infer import target collection types

## [0.1.11](https://github.com/instar-luau/instar/compare/v0.1.10...v0.1.11) - 2026-10-27

### Fixed

- **core:** keep assignment operators attached to targets

## [0.1.10](https://github.com/instar-luau/instar/compare/v0.1.9...v0.1.10) - 2026-10-27

### Fixed

- **bridge:** preserve filesystem context for mapped imports

### Other

- **bridge:** centralize typed module identities

## [0.1.9](https://github.com/instar-luau/instar/compare/v0.1.8...v0.1.9) - 2026-10-26

### Fixed

- **core:** expand home-relative module aliases

## [0.1.8](https://github.com/instar-luau/instar/compare/v0.1.7...v0.1.8) - 2026-10-26

### Fixed

- **core:** accept Secret-valued HTTP request URLs
- **bridge:** narrow QueryDescendants class selectors

## [0.1.7](https://github.com/instar-luau/instar/compare/v0.1.6...v0.1.7) - 2026-10-26

### Fixed

- **core:** restart failed sourcemap watch generators
- **core:** filter auto-imports by script runtime

## [0.1.6](https://github.com/instar-luau/instar/compare/v0.1.5...v0.1.6) - 2026-10-25

### Added

- **assets:** import Creator Docs documentation

### Fixed

- **bridge:** resolve relative imports from script instances
- isolate filesystem and Roblox module resolution
- **bridge:** unify Roblox vector type identities
- **bridge:** use authoritative module identities for semantic queries
- **bridge:** expand synthetic table names in type presentations

### Other

- **assets:** satisfy Creator Docs importer lints
- **core:** format import generation
- **bridge:** avoid temporary strings in builtin names

## [0.1.5](https://github.com/instar-luau/instar/compare/v0.1.4...v0.1.5) - 2026-10-24

### Added

- **cli:** associate published schema without generation

## [0.1.4](https://github.com/instar-luau/instar/compare/v0.1.3...v0.1.4) - 2026-10-23

### Added

- **assets:** import authoritative Luau documentation

### Fixed

- **server:** skip source-less documentation fallbacks

### Other

- apply boolean naming prefixes

## [0.1.3](https://github.com/instar-luau/instar/compare/v0.1.2...v0.1.3) - 2026-10-23

### Fixed

- resolve declaration documentation across editor features
- **bridge:** compact composite inlay hint types
- **bridge:** preserve named types in bounded presentations

### Other

- expand readme and document configuration

## [0.1.2](https://github.com/instar-luau/instar/compare/v0.1.1...v0.1.2) - 2026-10-23

### Fixed

- **bridge:** collapse oversized anonymous table hints
- **bridge:** clarify enum and overload hover presentation

### Other

- **server:** resolve document links on demand
- **core:** share workspace dependency observations
- **bridge:** reuse occurrence and workspace indexes
- **bridge:** check dependency-ready modules in parallel
- **server:** prioritize interactive editor requests

## [0.1.1](https://github.com/instar-luau/instar/compare/v0.1.0...v0.1.1) - 2026-10-22

### Other

- update Cargo.lock dependencies
- update Cargo.toml dependencies

## [0.1.0] - 2026-10-23

### Added

- Initial release.
