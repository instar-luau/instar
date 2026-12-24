Output media/terminal.gif

Require instar

Set Shell bash
Set FontFamily "MesloLGS Nerd Font Mono"
Set FontSize 22
Set Width 1280
Set Height 880
Set Framerate 24
Set Padding 32
Set TypingSpeed 60ms
Set Theme { "name": "Instar", "background": "#081817", "foreground": "#f8f8f5", "cursor": "#99ebb6", "selection": "#304743", "black": "#263b38", "red": "#ff9887", "green": "#99ebb6", "yellow": "#f2d58a", "blue": "#8fc7ff", "magenta": "#d8b4fe", "cyan": "#8fe3dc", "white": "#b8c3bf", "brightBlack": "#607571", "brightRed": "#ffb3a6", "brightGreen": "#baffd0", "brightYellow": "#ffe6a8", "brightBlue": "#b3d9ff", "brightMagenta": "#e6ccff", "brightCyan": "#b5f0eb", "brightWhite": "#ffffff" }

Env CLICOLOR_FORCE "1"

Hide
Type "cp -r media/arena $(mktemp -d)/arena && cd $_"
Enter
Type "correct() { sed -i 's/tostring(index)/index/' server/rounds.luau; sed -i 's/Color3.new/Color3.fromRGB/' shared/waves.luau; }"
Enter
Ctrl+L
Show

Sleep 500ms
Type "instar check"
Enter
Sleep 5s

Ctrl+L
Type "instar lint"
Enter
Sleep 5s

Ctrl+L
Type "instar lint --fix"
Enter
Sleep 4s

Ctrl+L
Type "instar format --preview"
Enter
Sleep 5s

Ctrl+L
Type "instar format"
Enter
Sleep 2s

Hide
Type "(sleep 7; correct) &>/dev/null & disown"
Enter
Ctrl+L
Show

Type "instar check --watch"
Enter
Sleep 9s
Ctrl+C
Sleep 500ms

Ctrl+L
Type "instar lint"
Enter
Sleep 1500ms
Type "instar format --check"
Enter
Sleep 4s
