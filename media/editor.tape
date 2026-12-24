Output media/editor.gif

Require instar
Require "ms"

Set Shell bash
Set FontFamily "MesloLGS Nerd Font Mono"
Set FontSize 22
Set Width 1440
Set Height 900
Set Padding 0
Set Framerate 24
Set TypingSpeed 110ms
Set Theme "Catppuccin Mocha"

Hide
Type "cp -r media/arena $(mktemp -d)/arena && cd $_"
Enter
Type "ms server/rounds.luau"
Enter
Sleep 4s
Type ":theme catppuccin_mocha"
Enter
Type ":goto 27"
Enter
Sleep 2s
Show
Sleep 3s

Type `/tostring\(index\)`
Enter
Escape
Type "cindex"
Escape
Sleep 3s

Type "/calculate"
Enter
Escape
Space
Type "k"
Sleep 4s
Escape
Type "gd"
Sleep 3s

Space
Type "r"
Ctrl+U
Type "payout"
Enter
Sleep 2s
Ctrl+O
Sleep 4s

Type ":open server/spawning.luau"
Enter
Sleep 2s
Type "/Anchored"
Enter
Escape
Type "cAnch"
Sleep 1s
Ctrl+X
Sleep 4s
Escape
Escape
Type "u"
Sleep 500ms

Type ":open server/main.server.luau"
Enter
Sleep 2s
Type ":goto 8"
Enter
Type "oprint(#waves"
Sleep 2s
Tab
Sleep 2s
Enter
Sleep 4s
Escape

Type ":open shared/waves.luau"
Enter
Sleep 2s
Type "/fromRGB"
Enter
Escape
Space
Type "k"
Sleep 4s
