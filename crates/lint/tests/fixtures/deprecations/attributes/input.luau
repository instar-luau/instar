@deprecated
local function a()
	a()
end

@[deprecated { use = "c" }]
function b() end

@[deprecated { reason = "It is slow." }]
local function d() end

a()
b()
d()
print(a)

local function e() end
e()
