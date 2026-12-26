--!strict
local first: Vector3 = vector.create(1, 2, 3)
local second: vector = Vector3.new(1, 2, 3)
local sum: string = first + second
local length: string = vector.magnitude(second)
first.X = 1
print(second.x, first.y, first.z)
print(first.magnitude)
