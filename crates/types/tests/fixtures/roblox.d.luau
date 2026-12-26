declare extern type Vector3 with
	read X: number
	read Y: number
	read Z: number
	read Magnitude: number
	read x: number
	read y: number
	read z: number
	read magnitude: number
	function Dot(self, other: Vector3): number
	function __add(self, other: Vector3): Vector3
end

declare Vector3: {
	new: (x: number?, y: number?, z: number?) -> Vector3,
}

declare extern type Object with
	read ClassName: string
	function IsA(self, className: string): boolean
	function GetPropertyChangedSignal(self, property: string): any
end

declare extern type Instance extends Object with
	Name: string
	Parent: Instance?
	Secret: string
	read UniqueId: string
	function Destroy(self): nil
	function FindFirstAncestor(self, name: string): Instance?
	function FindFirstAncestorOfClass(self, className: string): Instance?
	function FindFirstAncestorWhichIsA(self, className: string): Instance?
	function FindFirstChild(self, name: string, recursive: boolean?): Instance?
	function FindFirstChildOfClass(self, className: string): Instance?
	function FindFirstChildWhichIsA(self, className: string, recursive: boolean?): Instance?
	function GetChildren(self): { Instance }
	function QueryDescendants(self, selector: string): { Instance }
	function WaitForChild(self, childName: string): Instance
	function WaitForChild(self, childName: string, timeOut: number): Instance?
end

declare extern type Folder extends Instance with
end

declare extern type Part extends Instance with
	Position: Vector3
	Material: Enum.Material
end

declare extern type LuaSourceContainer extends Instance with
end

declare extern type Script extends LuaSourceContainer with
end

declare extern type LocalScript extends LuaSourceContainer with
end

declare extern type ModuleScript extends LuaSourceContainer with
end

declare extern type Workspace extends Instance with
	Gravity: number
end

declare extern type ReplicatedStorage extends Instance with
end

declare extern type ServerScriptService extends Instance with
end

declare extern type Players extends Instance with
	MaxPlayers: number
end

declare extern type ServiceProvider extends Instance with
	function GetService(self, className: string): Instance
end

declare extern type DataModel extends ServiceProvider with
	Workspace: Workspace
	workspace: Workspace
	PlaceId: number
end

declare Instance: {
	new: (className: string, parent: Instance?) -> Instance,
}

declare game: DataModel
declare script: LuaSourceContainer
declare workspace: Workspace
declare function warn(...: any): ()

declare extern type RemoteEvent extends Instance with
	OnServerEvent: any
	function FireServer(self, ...: any): ()
	function FireClient(self, player: Instance, ...: any): ()
end
