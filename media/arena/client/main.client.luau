local Players = game:GetService("Players")
local ReplicatedStorage = game:GetService("ReplicatedStorage")

local Display = require(script.Parent.display)
local Types = require(ReplicatedStorage.Shared.types)

local player = Players.LocalPlayer
local label = Display.create(player:WaitForChild("PlayerGui") :: PlayerGui)

ReplicatedStorage.Round.OnClientEvent:Connect(function(status: Types.Status)
	Display.update(label, status)
end)
