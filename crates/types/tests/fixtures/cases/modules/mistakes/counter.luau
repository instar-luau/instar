local counter = { count = 0 }

function counter.increment(amount: number)
	counter.count += amount
end

return counter
