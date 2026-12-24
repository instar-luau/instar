--!strict
local folder: never = script.Parent
local sibling: never = script.Parent.sibling
local module = require(script.Parent.sibling)
local value: string = module.value
local service: never = game.ReplicatedStorage
local through: never = game:GetService("ReplicatedStorage").shared
local world: never = workspace.model
local marker: never = workspace.marker
local top: never = game.Parent
local missing = script.Parent.missing
