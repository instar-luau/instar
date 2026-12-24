local a = {}
for key, value in pairs(source) do
	a[key] = value
end

local b = {}
for key, value in pairs(source) do
	b[value] = key
end

local c = { 1 }
for key, value in pairs(source) do
	c[key] = value
end

local d = {}
for key, value in pairs(source) do
	d[key] = value
	call()
end
