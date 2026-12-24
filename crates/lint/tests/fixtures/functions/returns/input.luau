local function a(x)
	if x then
		return 1
	end
end

local function b(x)
	if x then
		return 1
	end
	call()
end

local function c(x)
	if x then
		return
	end
end

local function d(x)
	if x then
		return 1
	else
		error("no")
	end
end

local function e(x)
	while true do
		if x then
			return 1
		end
	end
end

local function f(x)
	while true do
		if x then
			return 1
		end
		break
	end
end

local function g()
	local function nested()
		return 1
	end
	nested()
end

local function h(x)
	repeat
		return 1
	until x
end
