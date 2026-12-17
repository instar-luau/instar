local first, second = 1, 2
first = second
second = first
for index = 1, 10, 0 do print(index) end
while busy do end
local copy = {}
for key, value in pairs(items) do copy[key] = value end
local text = ""
for index = 1, 5 do
    text ..= tostring(math.sqrt(16) + math.sqrt(index))
end
