local a = { x = 1, x = 2 }
local b = { x = 1, ["x"] = 2 }
local c = { "one", [1] = "two" }
local d = { "one", [2] = "two" }
local e = { [1] = 1, [1.0] = 2 }
local f = { "one", x = 1 }
local g = { x = 1, y = 2 }
local h = { [k] = 1, [k] = 2 }
type T = { x: number, x: string }
type U = { read x: number, write x: string }
type V = { read x: number, x: string }
