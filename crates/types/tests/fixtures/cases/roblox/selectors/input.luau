--!strict
local parts: never = workspace:QueryDescendants("Part.tag#Name[Material = Grass]")
local either: never = workspace:QueryDescendants("Part, Folder > Script")
local relative: never = workspace:QueryDescendants("> Folder:has(> Part):not(.hidden)")
local named: never = workspace:QueryDescendants(".tag")
local unknown: never = workspace:QueryDescendants("Unknown")
local malformed: never = workspace:QueryDescendants("Part[")
