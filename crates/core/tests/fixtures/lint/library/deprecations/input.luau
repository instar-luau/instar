local t = {}
local _ = table.getn(t)
table.foreach(t, print)
local _ = getfenv(1)
setfenv(1, {})
local _ = getfenv()

@[deprecated{use = "modern", reason = "It leaks."}]
local function legacy()
	return legacy()
end

legacy()

@deprecated
function old() end

old()
