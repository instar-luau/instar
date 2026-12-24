--!strict
local count = 1
local function describe(value, extra: string)
	return value .. extra, true
end

for index, item in { "a" } do
	describe(item, "b")
end

local object = {}
function object:rename(name: string) end
object:rename("a")

local callback = function(value) end
