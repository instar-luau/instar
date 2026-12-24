local a = {}
a.field = 1

local b = {}
b.nested.field = 1

local c = {}
table.insert(c, 1)

local d = {}
local alias = d
alias.field = 1

local e = {}
function e.method() end

local f = {}
print(f.field)

local g = call()
g.field = 1
print(a, b, c, d, e, g)
