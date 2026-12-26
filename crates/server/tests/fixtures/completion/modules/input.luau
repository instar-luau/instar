--!strict
local theme = require("./theme")

local function first(colors: theme.$, style: theme.Style) end
local function second(style: theme.Style, colors: theme.$) end

print(first, second)
