-- instar-lint ignore unused_variable
local a = 1
local b = 1

-- instar-lint ignore
local c = 1

-- instar-lint off unused_variable
local d = 1
if x then
end
-- instar-lint on

-- instar-lint ignore empty_if, unused_variable
if x then
end
