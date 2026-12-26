--!strict
local function pair(): (number, number)
	return 1, 2
end

local unknown: any = nil

print($pair()$)
print($pair()$, 1)
print({ $pair()$ })
print($unknown()$)
print($tostring(pair())$)
print($("a"):rep(2)$)
