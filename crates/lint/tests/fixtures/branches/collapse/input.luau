if a then
	if b then
		call()
	end
end

if a then
	if b then
		call()
	else
		other()
	end
end

if a then
	call()
	if b then
		call()
	end
end

if a then
	if local c = b then
		call(c)
	end
end

if a then
	if b then
		call()
	end
elseif c then
	call()
end
