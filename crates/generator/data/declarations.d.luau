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

declare extern type Vector3 with
	function Angle(self, other: Vector3): number
	function Angle(self, other: Vector3, axis: Vector3): number
	function __unm(self): Vector3
end

declare extern type Vector2 with
	function Angle(self, other: Vector2): number
	function Angle(self, other: Vector2, signed: boolean): number
	function FuzzyEq(self, other: Vector2): boolean
	function FuzzyEq(self, other: Vector2, epsilon: number): boolean
	function __idiv(self, other: Vector2 | number): Vector2
	function __unm(self): Vector2
end

declare extern type Vector3int16 with
	function __unm(self): Vector3int16
end

declare extern type Vector2int16 with
	function __unm(self): Vector2int16
end

declare extern type UDim2 with
	function __unm(self): UDim2
end

declare extern type UDim with
	function __unm(self): UDim
end

declare extern type CFrame with
	function ToEulerAngles(self): (number, number, number)
	function ToEulerAngles(self, order: Enum.RotationOrder): (number, number, number)
	function FuzzyEq(self, other: CFrame): boolean
	function FuzzyEq(self, other: CFrame, epsilon: number): boolean
end

declare extern type RBXScriptConnection with
	read connected: boolean
	function disconnect(self): ()
end

declare extern type UserSettings with
	GameSettings: UserGameSettings
	function GetService(self, service: "UserGameSettings"): UserGameSettings
end

declare extern type Instance with
	function WaitForChild(self, name: string): Instance
	function WaitForChild(self, name: string, timeout: number): Instance?
end

declare extern type RunService with
	function BindToRenderStep(self, name: string, priority: number, func: ((delta: number) -> ())): ()
end

declare extern type TextChatService with
	ChatWindowConfiguration: ChatWindowConfiguration
	ChatInputBarConfiguration: ChatInputBarConfiguration
	BubbleChatConfiguration: BubbleChatConfiguration
	ChannelTabsConfiguration: ChannelTabsConfiguration
end

declare extern type OrderedDataStore with
	function GetAsync(self, key: string, options: DataStoreGetOptions?): (number?, DataStoreKeyInfo?)
	function RemoveAsync(self, key: string): (number?, DataStoreKeyInfo?)
	function SetAsync(self, key: string, value: number, userIds: { number }?, options: DataStoreSetOptions?): string
	function UpdateAsync(
		self,
		key: string,
		transformFunction: ((number?, DataStoreKeyInfo) -> (number, { number }?, {}?))
	): (number?, DataStoreKeyInfo)
end

declare extern type CaptureService with
	function TakeCapture(self, onCaptureReady: (capture: Capture) -> (), params: CaptureParams): ()
end

declare extern type AvatarCreationService with
	function AutoSetupAvatarNewAsync(
		self,
		player: Player,
		autoSetupParams: AutoSetupParams,
		progressCallback: ((progressInfo: { Progress: number }) -> ())?
	): string
end

declare extern type TweenService with
	function SmoothDamp(
		self,
		current: number,
		target: number,
		velocity: number,
		smoothTime: number,
		maxSpeed: number?,
		dt: number?
	): (number, number)
	function SmoothDamp(
		self,
		current: Vector2,
		target: Vector2,
		velocity: Vector2,
		smoothTime: number,
		maxSpeed: number?,
		dt: number?
	): (Vector2, Vector2)
	function SmoothDamp(
		self,
		current: Vector3,
		target: Vector3,
		velocity: Vector3,
		smoothTime: number,
		maxSpeed: number?,
		dt: number?
	): (Vector3, Vector3)
	function SmoothDamp(
		self,
		current: CFrame,
		target: CFrame,
		velocity: CFrame,
		smoothTime: number,
		maxSpeed: number?,
		dt: number?
	): (CFrame, CFrame)
end

declare extern type EditableMesh with
	function BatchAdd(
		self,
		attr: Enum.MeshAttribute,
		data: { Vector3 } | { Vector2 } | { Color3 } | { { number } },
		alphas: { number }?
	): { number }
end

declare CatalogSearchParams: {
	new: () -> CatalogSearchParams,
}

declare debug: {
	info: typeof(debug.info),
}

declare utf8: {
	codes: typeof(utf8.codes),
	len: typeof(utf8.len),
	graphemes: (string, number?, number?) -> (() -> (number, number)),
}

declare Axes: {
	new: (...(Enum.Axis | Enum.NormalId)) -> Axes,
}

declare Faces: {
	new: (...Enum.NormalId) -> Faces,
}

declare BrickColor: {
	Random: () -> BrickColor,
	new: (() -> BrickColor)
		& ((value: number) -> BrickColor)
		& ((red: number, green: number) -> BrickColor)
		& ((red: number, green: number, blue: number) -> BrickColor)
		& ((name: string) -> BrickColor)
		& ((color: Color3) -> BrickColor),
}

declare Vector2: {
	new: (x: number?, y: number?) -> Vector2,
	min: (...Vector2) -> Vector2,
	max: (...Vector2) -> Vector2,
}

declare Vector2int16: {
	new: (x: number?, y: number?) -> Vector2int16,
}

declare Vector3: {
	fromNormalId: (normal: Enum.NormalId) -> Vector3,
	fromAxis: (axis: Enum.Axis) -> Vector3,
	min: (...Vector3) -> Vector3,
	max: (...Vector3) -> Vector3,
}

declare Vector3int16: {
	new: (x: number?, y: number?, z: number?) -> Vector3int16,
}

declare UDim: {
	new: (scale: number?, offset: number?) -> UDim,
}

declare UDim2: {
	new: ((xScale: number?, xOffset: number?, yScale: number?, yOffset: number?) -> UDim2)
		& ((x: UDim, y: UDim?) -> UDim2),
}

declare Random: {
	new: (seed: number?) -> Random,
}

declare CFrame: {
	fromMatrix: ((position: Vector3, right: Vector3, up: Vector3) -> CFrame)
		& ((position: Vector3, right: Vector3, up: Vector3, back: Vector3) -> CFrame),
	lookAt: ((position: Vector3, target: Vector3) -> CFrame)
		& ((position: Vector3, target: Vector3, up: Vector3) -> CFrame),
	lookAlong: ((position: Vector3, direction: Vector3) -> CFrame)
		& ((position: Vector3, direction: Vector3, up: Vector3) -> CFrame),
	fromEulerAngles: ((x: number, y: number, z: number) -> CFrame)
		& ((x: number, y: number, z: number, order: Enum.RotationOrder) -> CFrame),
}

declare Font: {
	new: ((family: string) -> Font)
		& ((family: string, weight: Enum.FontWeight) -> Font)
		& ((family: string, weight: Enum.FontWeight, style: Enum.FontStyle) -> Font),
	fromName: ((name: string) -> Font)
		& ((name: string, weight: Enum.FontWeight) -> Font)
		& ((name: string, weight: Enum.FontWeight, style: Enum.FontStyle) -> Font),
	fromId: ((identifier: number) -> Font)
		& ((identifier: number, weight: Enum.FontWeight) -> Font)
		& ((identifier: number, weight: Enum.FontWeight, style: Enum.FontStyle) -> Font),
}

declare NumberSequence: {
	new: ((start: number, finish: number?) -> NumberSequence)
		& ((keypoints: { NumberSequenceKeypoint }) -> NumberSequence),
}

declare ColorSequence: {
	new: ((start: Color3, finish: Color3?) -> ColorSequence)
		& ((keypoints: { ColorSequenceKeypoint }) -> ColorSequence),
}

declare NumberSequenceKeypoint: {
	new: (time: number, value: number, envelope: number?) -> NumberSequenceKeypoint,
}

declare User: {
	fromId: ((identifier: number) -> User)
		& ((identifier: number, domain: Enum.DomainType, domainIdentifier: number) -> User),
}

declare SharedTable: {
	new: (() -> SharedTable) & ((value: { [any]: any }) -> SharedTable),
	clone: ((value: SharedTable) -> SharedTable) & ((value: SharedTable, deep: boolean) -> SharedTable),
	cloneAndFreeze: ((value: SharedTable) -> SharedTable) & ((value: SharedTable, deep: boolean) -> SharedTable),
	update: (value: SharedTable, key: string | number, callback: (any) -> any) -> (),
}

declare PathWaypoint: {
	new: (() -> PathWaypoint) & ((position: Vector3, action: Enum.PathWaypointAction?, label: string?) -> PathWaypoint),
}

declare DateTime: {
	fromIsoDate: (isoDate: string) -> DateTime?,
	fromUnixTimestamp: (() -> DateTime) & ((seconds: number) -> DateTime),
	fromUnixTimestampMillis: (() -> DateTime) & ((milliseconds: number) -> DateTime),
	fromUniversalTime: (() -> DateTime)
		& ((year: number) -> DateTime)
		& ((year: number, month: number) -> DateTime)
		& ((year: number, month: number, day: number) -> DateTime)
		& ((year: number, month: number, day: number, hour: number) -> DateTime)
		& ((year: number, month: number, day: number, hour: number, minute: number) -> DateTime)
		& ((year: number, month: number, day: number, hour: number, minute: number, second: number) -> DateTime)
		& (
			(
				year: number,
				month: number,
				day: number,
				hour: number,
				minute: number,
				second: number,
				millisecond: number
			) -> DateTime
		),
	fromLocalTime: (() -> DateTime)
		& ((year: number) -> DateTime)
		& ((year: number, month: number) -> DateTime)
		& ((year: number, month: number, day: number) -> DateTime)
		& ((year: number, month: number, day: number, hour: number) -> DateTime)
		& ((year: number, month: number, day: number, hour: number, minute: number) -> DateTime)
		& ((year: number, month: number, day: number, hour: number, minute: number, second: number) -> DateTime)
		& (
			(
				year: number,
				month: number,
				day: number,
				hour: number,
				minute: number,
				second: number,
				millisecond: number
			) -> DateTime
		),
}

declare DockWidgetPluginGuiInfo: {
	new: (() -> DockWidgetPluginGuiInfo)
		& ((state: Enum.InitialDockState) -> DockWidgetPluginGuiInfo)
		& ((state: Enum.InitialDockState, enabled: boolean) -> DockWidgetPluginGuiInfo)
		& ((state: Enum.InitialDockState, enabled: boolean, override: boolean) -> DockWidgetPluginGuiInfo)
		& (
			(
				state: Enum.InitialDockState,
				enabled: boolean,
				override: boolean,
				width: number
			) -> DockWidgetPluginGuiInfo
		)
		& (
			(
				state: Enum.InitialDockState,
				enabled: boolean,
				override: boolean,
				width: number,
				height: number
			) -> DockWidgetPluginGuiInfo
		)
		& (
			(
				state: Enum.InitialDockState,
				enabled: boolean,
				override: boolean,
				width: number,
				height: number,
				minimumWidth: number
			) -> DockWidgetPluginGuiInfo
		)
		& (
			(
				state: Enum.InitialDockState,
				enabled: boolean,
				override: boolean,
				width: number,
				height: number,
				minimumWidth: number,
				minimumHeight: number
			) -> DockWidgetPluginGuiInfo
		),
}

declare TweenInfo: {
	new: (() -> TweenInfo)
		& ((time: number) -> TweenInfo)
		& ((time: number, style: Enum.EasingStyle) -> TweenInfo)
		& ((time: number, style: Enum.EasingStyle, direction: Enum.EasingDirection) -> TweenInfo)
		& ((time: number, style: Enum.EasingStyle, direction: Enum.EasingDirection, repeatCount: number) -> TweenInfo)
		& (
			(
				time: number,
				style: Enum.EasingStyle,
				direction: Enum.EasingDirection,
				repeatCount: number,
				reverses: boolean
			) -> TweenInfo
		)
		& (
			(
				time: number,
				style: Enum.EasingStyle,
				direction: Enum.EasingDirection,
				repeatCount: number,
				reverses: boolean,
				delayTime: number
			) -> TweenInfo
		),
}

declare NumberRange: {
	new: (minimum: number, maximum: number?) -> NumberRange,
}

declare Ray: {
	new: (() -> Ray) & ((origin: Vector3) -> Ray) & ((origin: Vector3, direction: Vector3) -> Ray),
}

declare Region3: {
	new: (() -> Region3) & ((minimum: Vector3) -> Region3) & ((minimum: Vector3, maximum: Vector3) -> Region3),
}

declare Region3int16: {
	new: (() -> Region3int16)
		& ((minimum: Vector3int16) -> Region3int16)
		& ((minimum: Vector3int16, maximum: Vector3int16) -> Region3int16),
}

declare FloatCurveKey: {
	new: ((time: number, value: number) -> FloatCurveKey)
		& ((time: number, value: number, interpolation: Enum.KeyInterpolationMode) -> FloatCurveKey),
}

declare RotationCurveKey: {
	new: ((time: number, value: CFrame) -> RotationCurveKey)
		& ((time: number, value: CFrame, interpolation: Enum.KeyInterpolationMode) -> RotationCurveKey),
}

declare ValueCurveKey: {
	new: ((time: number, value: any) -> ValueCurveKey)
		& ((time: number, value: any, interpolation: Enum.KeyInterpolationMode) -> ValueCurveKey),
}
