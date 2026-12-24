local function f(first, second, _third, ...)
	return second
end

function object:method(value) end

for index, item in f() do
	print(item)
end

for step = 1, 3 do
	print(1)
end
