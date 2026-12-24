--!strict
local text = "a"
local point = { x = 1, y = "two", move = function(self: any, by: number) end }

print(point.$)
print(text:$)
