local values = { 1, name = "\q" }
local fallback = ready and values or {}
local check = typeof(fallback == "table")
return values == {}, check == 0 / 0, 1 % (2 - 2)
