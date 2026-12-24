--!strict
local value = 1
local function double(number: number)
	return number * 2
end

local fre$sh = dou$ble(val$ue)
local function nested(inp$ut: string)
	local result = inp$ut
	return { size = #res$ult }
end

pri$nt(val$ue, nested("a").si$ze)
