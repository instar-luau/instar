--!strict
local part = require("./part")
local literal = 1
local computed = literal + 1
local table_ = { first = 1, second = "two", third = { fourth = true, fifth = { 1, 2 } } }

--- Adds numbers.
--- @param left First number.
local function add(left: number, right: number)
	return left + right
end

local left = 1
add(left, computed)
add(part.left, 2)
add(1 + left, 2)
for index, value in { "a" } do
	print(index, value)
end
