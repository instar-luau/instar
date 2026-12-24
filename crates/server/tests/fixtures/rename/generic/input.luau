--!strict
-- Long enough that the lines of both files differ.
local proxy = require("./proxy")

local task: proxy.Task<number> = {
	name = "count",
	run = function(value)
		print(value)
	end,
}

print(task.na$me)
