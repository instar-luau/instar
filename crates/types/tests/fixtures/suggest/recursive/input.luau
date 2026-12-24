--!strict
local Session = {}
Session.__index = Session

type Session = setmetatable<{ name: string, next: Session? }, typeof(Session)>

function Session.new(name: string): Session
	return setmetatable({ name = name, next = nil :: Session? }, Session)
end

function Session.rename(self: Session, name: string) end

function Session:reset() end

local session = Session.new("a")
session.$name = "b"
session:$reset()
Session.$new("c")
