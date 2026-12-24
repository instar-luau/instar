if a then
	call()
elseif b then
	call()
elseif a then
	call()
end

local b = x and y and x
local c = x or y or x
local d = x and x or y
local e = if a then 1 elseif a then 2 else 3
local f = x and (y and x)

if call() then
	call()
elseif call() then
	call()
end

if a then
	if a then
		call()
	end
end
