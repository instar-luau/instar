math.floor(1.5)
string.upper(text)
table.concat(list)
table.sort(list)
string.gsub(text, "a", callback)
local value = math.floor(1.5)

pcall(call)
xpcall(call, handler)
local ok = pcall(call)
local succeeded, message = pcall(call)
if succeeded then
	print(message)
end

do
	local math = require("./math")
	math.floor(1.5)
	local pcall = call
	pcall(call)
end
