# Instar

Open a `.luau` file in a trusted workspace to start Instar. For `.lua`, select **Luau** as the language mode or set:

```json
{
  "files.associations": {
    "*.lua": "luau"
  }
}
```

Use `instar.toml` for project settings and **Instar** in VS Code settings for folder preferences. To override the bundled server, set `instar.executable` to an absolute path in user settings and reload the window.

In the Command Palette, search **Instar:** to view logs, restart, or stop the server.

## License

[MIT](LICENSE) © ohirume.
