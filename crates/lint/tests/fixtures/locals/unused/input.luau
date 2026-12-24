local a = 1
local b = call()
local c = require("./c")
local _ignored = 1
local function d() end
local function e() return e() end
local f
f = 1
local g = 1
g += 1
local h, i = 1, 2
print(i)
local object = {}
object.field = 1
local Types = require("./types")
type Alias = Types.Alias
local list = {}
for index, item in list do
	print(item)
end
local function j(first, second)
	return second
end
j()
local k: typeof(a) = nil
export type Shape = { value: number }
local function l() end; print(1)
if local m = call() then
	print(1)
end
