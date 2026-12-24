local Box = {}
Box.__index = Box

function Box.new()
	return setmetatable({ size = 1 }, Box)
end

function Box:gr$ow()
	self:shrink()
end

function Box:shrink() end

local actions = {
	run = function()
		Box.new():grow()
	end,
}

actions.ru$n()

return Box
