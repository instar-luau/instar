declare extern type Part extends Instance with
	Size: number
	function Move(self, by: number): ()
end
declare function print(value: any): ()

class Point
	public x: number
	function length(self)
		return self.x
	end
end
