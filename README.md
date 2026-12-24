<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="media/logo-dark.svg">
    <img src="media/logo-light.svg" alt="Instar" width="128">
  </picture>
</p>

<h1 align="center">Instar</h1>

<p align="center">
  A <a href="https://luau.org/">Luau</a> language server, type checker, formatter, and linter for Roblox and standalone Luau.
</p>

<p align="center">
  <a href="https://github.com/instar-luau/instar/releases"><img src="https://img.shields.io/github/v/release/instar-luau/instar" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/instar-luau/instar" alt="MIT license"></a>
</p>

<p align="center">
  <a href="https://instar-luau.github.io/docs/">Documentation</a> ·
  <a href="https://instar-luau.github.io/docs/editors/">Editor setup</a> ·
  <a href="https://instar-luau.github.io/docs/configuration/">Configuration</a> ·
  <a href="https://instar-luau.github.io/docs/rules/">Lint rules</a>
</p>

Instar reads [Rojo](https://rojo.space/) `*.project.json` files directly and loads Roblox types automatically.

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

**Editors:** [VS Code](https://marketplace.visualstudio.com/items?itemName=Instar.instar), [Open VSX](https://open-vsx.org/extension/Instar/instar), and [setup for Neovim, Zed, Helix, and Mitos](https://instar-luau.github.io/docs/editors/).

## Usage

```sh
instar check
instar lint --fix
instar format
```

The CLI and editor share [`instar.toml`](https://instar-luau.github.io/docs/configuration/). See the [command-line guide](https://instar-luau.github.io/docs/cli/) for paths, watch mode, and CI.

## Acknowledgments

Thanks to these projects for their work on Luau tooling and the ideas Instar builds on:

- [luau-lsp](https://github.com/JohnnyMorganz/luau-lsp)
- [StyLua](https://github.com/JohnnyMorganz/StyLua)
- [Selene](https://github.com/Kampfkarren/selene)
- [Larvae](https://github.com/larvae-luau/larvae)

## License

[MIT](LICENSE).
