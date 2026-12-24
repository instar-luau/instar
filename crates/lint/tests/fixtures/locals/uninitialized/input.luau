local a
print(a)

local b
b = 1
print(b)

local c = nil
print(c)

local d, e = call()
print(e, d)

local f, g = 1
print(f, g)

local _ = call()
print(_)

for _, item in list do
	print(item)
end

local h: number
local function read()
	return h
end
read()
