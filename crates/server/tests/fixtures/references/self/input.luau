local Box = { count = 0 }
Box.__index = Box

function Box:grow()
	self.count += 1
	self:shr$ink()
	self.missing = self.cou$nt
end

function Box:shrink() end

Box:shrink()

return Box
