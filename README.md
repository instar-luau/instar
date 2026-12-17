<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="media/logo-dark.svg">
    <img src="media/logo-light.svg" alt="Instar" width="128">
  </picture>
</p>

<h1 align="center">Instar</h1>

<p align="center">
  Type checking, formatting, linting, and a language server for <a href="https://luau.org/">Luau</a>, with Roblox support.
</p>

<p align="center">
  <a href="https://github.com/instar-luau/instar/releases"><img src="https://img.shields.io/github/v/release/instar-luau/instar" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/instar-luau/instar" alt="MIT license"></a>
</p>

With Rojo on `PATH`, Instar generates sourcemaps from `*.project.json` and loads Roblox types automatically.

![Instar checking, linting, and formatting a Roblox project](media/terminal.gif)

<details>
<summary>Editor demo in Mitos</summary>

![Instar language-server features in Mitos](media/editor.gif)

</details>

## Install

**macOS or Linux**

```sh
curl -LsSf https://github.com/instar-luau/instar/releases/latest/download/instar-cli-installer.sh | sh
```

**Windows (PowerShell)**

```powershell
irm https://github.com/instar-luau/instar/releases/latest/download/instar-cli-installer.ps1 | iex
```

**mise**

```sh
mise use github:instar-luau/instar
```

[Archives](https://github.com/instar-luau/instar/releases): macOS, Linux (glibc), and Windows on x86-64 and ARM64.

## Usage

Pass files, directories, globs, or `-` for stdin. The default is the current directory.

```sh
instar check
instar check src --watch
instar lint --json
instar format --check
```

`format --check` fails on unformatted files. `format` and `lint --fix` write changes unless you add `--preview`.

## Configuration

The CLI and editor share [`instar.toml`](configuration.md), `.luaurc`, and `.config.luau`.

```toml
exclude = ["Packages/**"]

[check]
mode = "strict"

[format]
indent_style = "spaces"
width = 100
```

[Lint rules and automatic fixes](rules.md)

## Editor

| Editor        | Setup                                           |
| ------------- | ----------------------------------------------- |
| VS Code       | [Marketplace] · [Open VSX] · [Configuration]    |
| Zed           | [Development extension](editors/zed)            |
| Neovim 0.11+  | [Native LSP][neovim] in `init.lua`              |
| Helix         | [`languages.toml`][helix]                       |
| Mitos         | [`languages.toml`][mitos]                       |
| Other editors | Run `instar server` over stdio at project root. |

[Marketplace]: https://marketplace.visualstudio.com/items?itemName=Instar.instar
[Open VSX]: https://open-vsx.org/extension/Instar/instar
[Configuration]: editors/vscode/README.md
[neovim]: https://neovim.io/doc/user/lsp.html
[helix]: https://docs.helix-editor.com/languages.html
[mitos]: https://mitos.computer/docs/configuration#languagestoml-reference

<details>
<summary>Zed</summary>

1. [Install Rust via rustup](https://zed.dev/docs/extensions/developing-extensions) and clone this repository.
2. Run **zed: install dev extension** from the command palette and select `editors/zed`.

Zed uses `instar` from `PATH` or downloads it automatically.

</details>

<details>
<summary>Neovim 0.11+</summary>

[Install Instar](#install) on `PATH` and add this to `init.lua`:

```lua
vim.lsp.config("instar", {
    cmd = { "instar", "server" },
    filetypes = { "luau" },
    root_markers = { "instar.toml", "default.project.json", ".git" },
})

vim.lsp.enable("instar")
```

</details>

<details>
<summary>Helix and Mitos</summary>

[Install Instar](#install) on `PATH` and override the built-in Luau server in `languages.toml`:

```toml
[language-server.luau]
command = "instar"
args = ["server"]
```

</details>

## Acknowledgments

Thanks to these projects for their work on Luau tooling and the ideas Instar builds on:

- [luau-lsp](https://github.com/JohnnyMorganz/luau-lsp)
- [StyLua](https://github.com/JohnnyMorganz/StyLua)
- [Selene](https://github.com/Kampfkarren/selene)
- [Larvae](https://github.com/larvae-luau/larvae)

## License

[MIT](LICENSE).
