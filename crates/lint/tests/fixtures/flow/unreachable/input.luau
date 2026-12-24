local function a()
	do
		return
	end
	call()
	call()
end

local function b()
	if x then
		return 1
	else
		error("no")
	end
	call()
end

local function c()
	error("no")
	return nil
end

local function d()
	assert(false)
	call()
end

local function e()
	if x then
		return
	end
	call()
end

while x do
	do
		break
	end
	call()
end

while x do
	do
		continue
	end
	call()
end

local function f()
	while true do
		return
	end
	call()
end
