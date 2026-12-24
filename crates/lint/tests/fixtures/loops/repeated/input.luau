local size = 9
local text = ""

for i = 1, 3 do
	call(math.sqrt(2), math.sqrt(size), math.sqrt(i))
	local scale = 4
	call(math.sqrt(scale))
	text = text .. i
	text ..= "!"

	local line = ""
	line ..= i
	call(line)

	defer(function()
		text ..= "later"
		return math.sqrt(2)
	end)
end

text ..= "end"
call(math.sqrt(2))

while x do
	while y do
		text = text .. "a" .. "b"
		text = "a" .. text
	end
end

repeat
	call(math.floor(1.5))
until math.floor(1.5) == 1
