if true then
	call()
elseif nil then
	call()
elseif {} then
	call()
elseif "" then
	call()
elseif function() end then
	call()
end

while true do
	call()
end

repeat
	call()
until false

while 1 do
	call()
end

if #list then
	call()
end

if not #list then
	call()
end

if #list > 0 then
	call()
end

local a = if false then 1 else 2
local b = if x then 1 else 2
