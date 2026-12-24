--!strict
type Overloaded = ((value: number) -> string) & ((value: string, extra: boolean?) -> number)
local overloaded: Overloaded = nil :: any
local list = { "a" }

local object = {}
function object:move<T>(by: T, ...: number): (T, boolean)
	return by, true
end

math.floor($1)
overloaded("a", $)
object:move(1, $)
table.insert(list, $"b")
print($)
