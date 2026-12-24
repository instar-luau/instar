--!strict
type Options = { kind: "circle" | "square", size: number }

local function pick(kind: "circle" | "square", size: number?) end
local function draw(options: Options) end

pick("$")
pick("c$", 1)
draw({ kind = "$", size = 1 })

local options: Options = { kind = "circle", size = 1 }
print(options["$"], options.kind == "$")
