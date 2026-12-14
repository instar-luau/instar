local shared = game:GetService("ReplicatedStorage")
local name = ...
local first = require(shared.Module)
local second = require(script["Module"])
local third = require(script:WaitForChild("Module", 5))
local fourth = require(workspace.Module)
local fifth = require(name)
return { first, second, third, fourth, fifth }
