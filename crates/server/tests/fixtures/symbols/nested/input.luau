--!strict
--- First comment,
--- in two lines.
local first = require("./part")
local second = require("./part").value

type Shape = { size: number, name: string }

-- #region Helpers
const function area(shape: Shape): number
	return shape.size
end

function first.scale(self: any, by: number)
	local inner = by
	return inner
end

function first:grow() end
-- #endregion

local settings = {
	width = 10,
	callback = function()
		local nested = 1
	end,
	["quoted"] = true,
}

if second then
	print(area)
elseif settings then
	print(
		first
	)
else
	print(settings)
end

--[[
	Block.
]]
return first
