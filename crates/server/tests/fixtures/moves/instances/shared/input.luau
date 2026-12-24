local storage = script.Parent
local tool = require(storage.tools.hammer)
local wait = require(script.Parent:WaitForChild("tools"):WaitForChild('hammer'))
local index = require(script.Parent["tools"]["hammer"])
local moved = require(storage.tools.saw)
local kept = require(storage.tools.drill)
return { tool, wait, index, moved, kept }
