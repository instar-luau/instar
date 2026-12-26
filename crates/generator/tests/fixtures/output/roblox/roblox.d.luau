declare workspace: Workspace

@deprecated
declare function tick(): number

type ContentId = string

type ProtectedString = string

type BinaryString = string

type QDir = string

type QFont = string

type TeleportData = boolean | buffer | number | string | { [number]: TeleportData } | { [string]: TeleportData }

@[deprecated { use = "task.spawn" }]
declare function spawn(callback: (dt: number, gt: number) -> ())

declare extern type SharedTable with
	[string | number]: any
	function __iter(self): (any, number) -> (number, any)
end

export type RBXScriptSignal<T... = ...any> = {
	Wait: (self: RBXScriptSignal<T...>) -> T...,
	Connect: (self: RBXScriptSignal<T...>, callback: (T...) -> ()) -> RBXScriptConnection,
	ConnectParallel: (self: RBXScriptSignal<T...>, callback: (T...) -> ()) -> RBXScriptConnection,
	Once: (self: RBXScriptSignal<T...>, callback: (T...) -> ()) -> RBXScriptConnection,
}

type HttpRequestOptions = {
	Url: string | Secret,
	Method: "GET" | "HEAD" | "POST" | "PUT" | "DELETE" | "CONNECT" | "OPTIONS" | "TRACE" | "PATCH" | nil,
	Headers: { [string]: string | Secret }?,
	Body: string?,
	Compress: Enum.HttpCompression?,
}

type HttpResponseData = {
	Success: boolean,
	StatusCode: number,
	StatusMessage: string,
	Headers: { [string]: string },
	Body: string?,
}

type HumanoidDescriptionAccessory = {
	AssetId: number,
	AccessoryType: Enum.AccessoryType,
	IsLayered: boolean,
	Order: number?,
	Puffiness: number?,
}

type BrushConfig = {
	AlphaBlendType: Enum.ImageAlphaType?,
	BlendIntensity: number,
	ColorBlendType: Enum.ImageCombineType?,
	Decal: EditableImage,
	FadeAngle: number,
}

type CaptureParams = {
	UICaptureMode: Enum.UICaptureMode?,
}

type GenerateModelInputs = {
	GenerateTextures: boolean?,
	Image: Content?,
	MaxTriangles: number?,
	Size: Vector3?,
	TextPrompt: string?,
}

type GenerateModelSchema = {
	PredefinedSchema: string?,
	SchemaDefinition: { Groups: { string } }?,
}

type VideoSamplerOptions = {
	Size: Enum.VideoSampleSize?,
}

@[deprecated { use = "plugin" }]
declare function PluginManager(): PluginManager

@[deprecated { use = 'game:GetService("DebuggerManager")' }]
declare function DebuggerManager(): DebuggerManager

@[deprecated { use = "task.delay" }]
declare function delay(delay: number?, callback: (dt: number, gt: number) -> ())

@[deprecated { use = "gcinfo" }]
declare function collectgarbage(mode: "count"): number

@[deprecated { use = 'game:GetService("Stats")' }]
declare function stats(): Stats

@[deprecated { use = "task.wait" }]
declare function wait(delay: number?): (number, number)

@[deprecated { use = "task.delay" }]
declare function Delay(delay: number?, callback: (dt: number, gt: number) -> ())

@[deprecated { use = "task.spawn" }]
declare function Spawn(callback: (dt: number, gt: number) -> ())

@[deprecated { use = "task.wait" }]
declare function Wait(delay: number?): (number, number)

@[deprecated { use = "elapsedTime" }]
declare function ElapsedTime(): number

@[deprecated { use = 'game:GetService("Stats")' }]
declare function Stats(): Stats

@[deprecated { use = "version" }]
declare function Version(): string

type ReflectedClassOrNil = ReflectedClass?

type ReflectedClasses = { ReflectedClass }

type ReflectedProperties = { ReflectedProperty }

type ProductIdentifierArray = { ProductIdentifier }

type InfoTypeArray = { Enum.InfoType }

type RankedItemArray = { RankedItem }

declare extern type DockWidgetPluginGuiInfo with
end

declare extern type ClipEvaluator with
end

declare extern type OpenCloudModel with
end

declare extern type ScopedInstanceIdentity with
end

declare extern type SystemAddress with
end

declare extern type UniqueId with
end

declare extern type WebViewParams with
end

declare extern type Collection with
	Enabled: boolean
	OnAdded: (instance: Instance) -> ()
	OnRemoved: (instance: Instance) -> ()
	OnHeartbeat: (instance: Instance, deltaTime: number) -> ()
	OnPreRender: (instance: Instance, deltaTime: number) -> ()
	OnPreAnimation: (instance: Instance, deltaTime: number) -> ()
	OnPreSimulation: (instance: Instance, deltaTime: number) -> ()
	OnPostSimulation: (instance: Instance, deltaTime: number) -> ()
	OnSimulate: (instance: Instance, deltaTime: number) -> ()
	OnPropertyChanged: { [string]: (instance: Instance) -> () }
	OnAttributeChanged: { [string]: (instance: Instance) -> () }
	function ForEach(self, callback: (instance: Instance) -> ()): ()
	function Destroy(self): ()
end

type CollectionHandle = Collection

declare extern type BrickColor with
end

declare extern type CFrame with
	read x: number
	read y: number
	read z: number
	read p: Vector3
	read rightVector: Vector3
	read upVector: Vector3
	read lookVector: Vector3
	function inverse(self): CFrame
	function lerp(self, goal: CFrame, alpha: number): CFrame
	function pointToObjectSpace(self, ...: Vector3): ...Vector3
	function pointToWorldSpace(self, ...: Vector3): ...Vector3
	function toAxisAngle(self): (Vector3, number)
	function toEulerAnglesXYZ(self): (number, number, number)
	function toObjectSpace(self, ...: CFrame): ...CFrame
	function toWorldSpace(self, ...: CFrame): ...CFrame
	function vectorToObjectSpace(self, ...: Vector3): ...Vector3
	function vectorToWorldSpace(self, ...: Vector3): ...Vector3
	function ToEulerAngles(self): (number, number, number)
	function ToEulerAngles(self, order: Enum.RotationOrder): (number, number, number)
	function FuzzyEq(self, other: CFrame): boolean
	function FuzzyEq(self, other: CFrame, epsilon: number): boolean
end

declare extern type Color3 with
	read r: number
	read g: number
	read b: number
	function lerp(self, color: Color3, alpha: number): Color3
end

declare extern type RBXScriptConnection with
	read connected: boolean
	function disconnect(self): ()
end

declare extern type Vector2 with
	read x: number
	read y: number
	read unit: Vector2
	read magnitude: number
	function lerp(self, v: Vector2, alpha: number): Vector2
	function Angle(self, other: Vector2): number
	function Angle(self, other: Vector2, signed: boolean): number
	function FuzzyEq(self, other: Vector2): boolean
	function FuzzyEq(self, other: Vector2, epsilon: number): boolean
	function __idiv(self, other: Vector2 | number): Vector2
	function __unm(self): Vector2
end

declare extern type Vector3 with
	read x: number
	read y: number
	read z: number
	read unit: Vector3
	read magnitude: number
	function Dot(self, other: Vector3): number
	function lerp(self, goal: Vector3, alpha: number): Vector3
	function Sample(self, points: { Vector3 }, material: Enum.Material | nil, ...: number): ({ number }, Enum.Material?)
	function __add(self, other: Vector3): Vector3
	function __unm(self): Vector3
	function Angle(self, other: Vector3): number
	function Angle(self, other: Vector3, axis: Vector3): number
end

declare task: {
	wait: (duration: number?) -> number,
}

export type ReflectedClass = { Name: string, Superclass: ReflectedClass? }

declare extern type Object with
	read ClassName: string
end

declare extern type Instance extends Object with
	Name: string
	Parent: Instance?
	function FindFirstChild(self, name: string, recursive: boolean?): Instance?
	function GetDescendants(self): { Instance }
	function children(self): { Instance }
	function WaitForChild(self, name: string): Instance
	function WaitForChild(self, name: string, timeout: number): Instance?
end

declare extern type Part extends Instance with
	Material: Enum.Material
	["Odd name"]: number
	read Mass: number
	read Cookie: string
	Touched: RBXScriptSignal<(Instance, Vector3)>
	OnUse: (argument0: { [string]: any }) -> (boolean, ...any)
	function Move(self, to: Vector3, ...: any): ()
end

declare extern type Workspace extends Instance with
end

declare extern type GenericSettings extends Instance with
end

declare extern type BasePart extends Instance with
end

declare extern type Weld extends Instance with
	Part0: BasePart?
	read Root: BasePart
	OnBreak: (weld: Weld) -> { Force: number, Reason: string? }
	function Attach(
		self,
		parts: { Instance },
		options: { Name: string, Scale: number? }?,
		handler: (part: BasePart) -> string?
	): { Parts: { BasePart } }
	function Record(self): any
	function Share(self, userId: number | User, user: User): ()
end

declare extern type RemoteEvent extends Instance with
	function FireServer(self): ()
	function FireClient(self): ()
end

declare extern type ServerStorage extends Instance with
end

declare Vector3: {
	fromNormalId: (normal: Enum.NormalId) -> Vector3,
	fromAxis: (axis: Enum.Axis) -> Vector3,
	min: (...Vector3) -> Vector3,
	max: (...Vector3) -> Vector3,
	zero: Vector3,
	new: (x: number?, y: number?, z: number?) -> Vector3
}

declare utf8: {
	codes: typeof(utf8.codes),
	len: typeof(utf8.len),
	graphemes: (string, number?, number?) -> (() -> (number, number)),
	char: typeof(utf8.char),
	charpattern: typeof(utf8.charpattern),
	codepoint: typeof(utf8.codepoint),
	offset: typeof(utf8.offset),
	nfcnormalize: (str: string) -> string
}

export type RaycastResult<T = BasePart> = {
	Instance: T,
	Position: Vector3,
	Normal: Vector3,
	Material: Enum.Material,
	Distance: number,
}

declare extern type GlobalSettings extends GenericSettings with
	Lua: LuaSettings
	Game: GameSettings
	Studio: Studio
	Network: NetworkSettings
	Physics: PhysicsSettings
	Rendering: RenderSettings
	Diagnostics: DebugSettings
	function GetFFlag(self, name: string): boolean
	function GetFVariable(self, name: string): string
end
