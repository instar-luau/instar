local ReplicatedStorage = game:GetService("ReplicatedStorage")
local shared = ReplicatedStorage:WaitForChild("shared")
local parent = script.Parent
local changed = script.Parent
changed = nil

require(shared.util)
require(ReplicatedStorage.shared.deep.leaf)
require(shared:FindFirstChild("leaf", true))
require(shared["util"])
require((parent :: typeof(script.Parent)).util)
require(game.Workspace.map.door)
require(workspace:WaitForChild("map", 5).door)
require(script:FindFirstAncestor("shared").util)
require(game.ServerScriptService.server.secret)
require("@deep/leaf")
require("@leaf")
require("@place/shared/util")
require [[./util]]

-- unresolved
require(changed.util)
require(script.Parent.Name)
require(shared:FindFirstChild("missing"))
require(shared.deep)
require("@loop")
require("util")
require(`./util`)
require(game.ServerScriptService.server.main)
local value = require("./util") :: any
