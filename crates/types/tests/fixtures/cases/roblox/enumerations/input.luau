--!strict
local grass: Enum.Material = Enum.Material.Grass
local wrong: Enum.Material = Enum.Shape.Ball
local missing = Enum.Material.Unknown
local items: never = Enum.Material:GetEnumItems()
local found: never = Enum.Shape:FromName("Ball")
local value: string = Enum.Shape.Ball.Value
local item: EnumItem = grass
local collection: Enum = Enum.Material
