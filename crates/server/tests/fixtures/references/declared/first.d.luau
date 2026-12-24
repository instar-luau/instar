--- Holds things.
declare extern type Box with
	size: number
	function open(self): ()
end

declare box: Box
