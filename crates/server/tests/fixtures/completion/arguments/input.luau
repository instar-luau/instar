--!strict
local Box = {}

function Box.open(name: string, force: number, quiet: boolean?): string
	return `{name}{force}{quiet}`
end

function Box:close(delay: number): () end

function Box.none() end

function Box.maybe(quiet: boolean?) end

Box.op$
Box:clo$
Box.clo$
Box.non$
Box.may$
