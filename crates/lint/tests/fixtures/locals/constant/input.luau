local a = 1
local b = 2
b = 3
local c, d = 1, 2
local e, f = 1, 2
f = 3
local g
local function h() end
local function i() end
i = nil
const j = 1
local k = {}
k.field = 1
for index = 1, 2 do
	print(index)
end
local function l(parameter)
	return parameter
end
print(a, b, c, d, e, f, g, h, j, k, l)
