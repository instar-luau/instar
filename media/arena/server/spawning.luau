local ReplicatedStorage = game:GetService("ReplicatedStorage")
local Workspace = game:GetService("Workspace")

local Configuration = require(ReplicatedStorage.Shared.configuration)
local Types = require(ReplicatedStorage.Shared.types)

local Spawning = {}

function Spawning.create(wave: Types.Wave): Folder
	local enemies = Instance.new("Folder")
	enemies.Name = "Enemies"

	for index = 1, wave.count do
		local angle = index / wave.count * math.pi * 2
		local offset = Vector3.new(math.cos(angle), 0, math.sin(angle)) * Configuration.spawnRadius
		local enemy = Instance.new("Part")
		enemy.Name = wave.enemy.name
		enemy.Size = Vector3.new(4, 6, 4)
		enemy.Anchored = true
		enemy.Color = wave.enemy.color
		enemy.Position = Workspace.Arena.Origin.Position + offset
		enemy:SetAttribute("Health", wave.enemy.health)
		enemy:SetAttribute("Speed", wave.enemy.speed)
		enemy.Parent = enemies
	end

	enemies.Parent = Workspace.Arena
	return enemies
end

function Spawning.clear(enemies: Folder)
	enemies:Destroy()
end

return Spawning
