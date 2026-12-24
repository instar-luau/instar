local ReplicatedStorage = game:GetService("ReplicatedStorage")
local Types = require(ReplicatedStorage.Shared.types)

local Display = {}

function Display.create(parent: PlayerGui): TextLabel
	local screen = Instance.new("ScreenGui")
	screen.Name = "Arena"
	screen.ResetOnSpawn = false

	local label = Instance.new("TextLabel")
	label.Name = "Status"
	label.Size = UDim2.fromOffset(360, 64)
	label.Position = UDim2.new(0.5, -180, 0, 24)
	label.BackgroundColor3 = Color3.fromRGB(30, 30, 46)
	label.TextColor3 = Color3.fromRGB(205, 214, 244)
	label.TextSize = 24
	label.Text = "Waiting for the next round"
	label.Parent = screen
	screen.Parent = parent
	return label
end

function Display.update(label: TextLabel, status: Types.Status)
	label.Text = string.format("%s | Wave %d | %ds", status.phase, status.wave, status.remaining)
end

return Display
