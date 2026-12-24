declare extern type Object with
	read ClassName: string
	function GetPropertyChangedSignal(self, property: string): any
end

declare extern type Instance extends Object with
	Name: string
	function FindFirstChild(self, name: string): Instance?
end

declare extern type DataModel extends Instance with
	Workspace: Workspace
end

declare extern type Workspace extends Instance with
	Gravity: number
	Material: Enum.Material
	["Fallen Parts"]: number
end

declare game: DataModel

@deprecated
declare function elapsedTime(): number

declare plugin: Instance
