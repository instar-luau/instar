local Box = {}
Box.__index = Box

function Box:grow()
	print(sel$f)
	self:shr$ink()
end

function Box:shrink() end

return Box
