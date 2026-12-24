--!strict
local parent = script.Parent
local awaited: never = parent:WaitForChild("child")
local limited: never = parent:WaitForChild("child", 1)
local found: never = parent:FindFirstChild("child")
local deep: never = parent:FindFirstChild("nested", true)
local ancestor: never = script:FindFirstAncestor("shared")
local storage: never = script:FindFirstAncestor("ReplicatedStorage")
local unknown: never = parent:WaitForChild("unknown")
local optional: never = parent:WaitForChild("unknown", 1)
local absent: never = parent:FindFirstChild("unknown")
