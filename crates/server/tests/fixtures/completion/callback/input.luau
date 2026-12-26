--!strict
local function connect(name: string, callback: (part: string, number) -> (), last: (() -> boolean)?) end

connect("a", $)
connect("a", print, $)
