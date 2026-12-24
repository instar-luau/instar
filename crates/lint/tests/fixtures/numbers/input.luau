local a = 9007199254740993
local b = 9007199254740992
local c = 0xffffffffffffffff
local d = 0x1_0000_0000_0000_0001
local e = 0b11
local f = 1e300
local g = 9_007_199_254_740_993

local h = x / 0
local i = x // 0
local j = x % 0
local k = 0 / 0
local l = 0 / x

if x == 0 / 0 or x ~= -(0 / 0) then
	call()
end
if x ~= x then
	call()
end
