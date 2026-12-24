--!strict
local function pick(kind: "a" | "b", handler: (value: number, extra: { name: string, size: number }) -> (string, boolean))
	return { kind = kind, handler = handler, more = { deep = { deeper = 1 } } }
end

local picked = pick("a", function() return "", true end)
local handler = picked.handler
local list = { { name = "one", position = { x = 1, y = 2 } } }
local union = if #list > 1 then "a rather long text" elseif #list > 2 then 5 else true
local functions = { first = pick, second = pick }
print(picked, handler, list, union, functions)
