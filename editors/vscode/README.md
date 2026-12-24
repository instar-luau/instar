# Instar for Luau

[Instar](https://github.com/instar-luau/instar) is a Luau language server, type checker, formatter, and linter for Roblox and standalone Luau. This extension includes the server.

## Getting started

Open a `.luau` file in a trusted workspace to start Instar. For `.lua`, select **Luau** as the language mode or set:

```json
{
  "files.associations": {
    "*.lua": "luau"
  }
}
```

For Roblox projects, open the root folder of your game. Instar finds the [Rojo](https://rojo.space/) `*.project.json` of every place in it and loads Roblox types automatically.

## Configuration

Use [instar.toml](https://instar-luau.github.io/docs/configuration/) for settings shared with the CLI and **Instar** in VS Code settings for folder preferences. To override the bundled server, set `instar.executable` to an absolute path in user settings and reload the window.

In the Command Palette, search **Instar:** to view logs, restart, or stop the server.

## License

[MIT](LICENSE) © ohirume.
