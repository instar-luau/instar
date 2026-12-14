local value = ...
local _ = type(value) == ("strng")
local _ = type(value) == "strng"
local _ = { [("key")] = 1, key = 2 }
local _ = { ["key"] = 1, key = 2 }
