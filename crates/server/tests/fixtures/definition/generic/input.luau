--!strict
-- Long enough that the lines of both files differ.
local proxy = require("./proxy")

local task: proxy.Task<number> = {
	na$me = "count",
	ru$n = function(value)
		print(value)
	end,
}

print(ta$sk.na$me)
