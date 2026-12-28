# Чужой код в этом моде

## Create Aeronautics, Simulated, Offroad

Перенесён код Create Aeronautics, Create Simulated и Create Offroad
(https://github.com/Creators-of-Aeronautics/Simulated-Project). Их модели, текстуры, звуки и переводы
(All Rights Reserved) сюда не входят.

* `src/balloon.rs` — `BalloonBuilder`, `BalloonLayerGraph`, `BalloonLayerData`, `Balloon`, `ServerBalloon`, `*LiftingGas`.
* `src/envelope.rs` — `EnvelopeBlock`, `EnvelopeEncasedShaftBlock`.
* `src/hot_air.rs` — `HotAirBurnerBlock(Entity)`, `HotAirBurnerValueBehaviour`, `SteamVentBlock(Entity)`,
  `BlockEntityLiftingGasProvider`, `BalloonMap`, `GustEntity`.
* `src/gas_fx.rs` — клиентская часть горелки и клапана, `HotAirBurnerRenderer`, `SteamVentRenderer`,
  `GasEmitterRenderHandler`, `BalloonBurnerSoundInstance`, `HotAirEmberParticle` (движение), `GustEntity`, `LerpedFloat` Catnip. Шейдер пламени не перенесён: он в закрытых `assets/`.
* `src/smart_propeller.rs` — поведение `SmartPropellerBlock(Entity)`, `BasePropellerBlockEntity`.
* `src/cannon.rs` — `MountedPotatoCannonBlock(Entity)`, `MountedPotatoCannonInventory`, `MountedPotatoCannonRenderer`.
* `src/crystal.rs`, `src/levitite.rs` — `LevititeCrystallizerManager`, `LevititeBlendTicker`, `LevititeBlendHelper`, `Levitite(Soul)CrystalPropagationContext`, `LevititeCatalystCrystallizationPacket`, `Levitating`, `AeroSpriteShift`.
* `src/sky.rs` — `SimulatedAdvancement`, `Converter`, `ItemEntityMixin`.
* `src/gimbal_sensor.rs` — `GimbalSensorBlock`, `GimbalSensorBlockEntity`, `GimbalSensorRenderer`, `GimbalSensorDisplaySource`.
* `src/nav_table.rs` — `NavTableBlock`, `NavTableBlockEntity`, `NavTableInventory`, `NavTableRenderer`, `NavigationTarget`, `CompassNavigationTarget`, `RecoveryCompassNavigationTarget`, `MapNavigationTarget`, `MagnetNavigationTarget`, `NavigationTableDisplaySource`.
* `src/steering_wheel.rs` — `SteeringWheelBlock`, `SteeringWheelBlockEntity`, `SteeringWheelHandler`, `SteeringWheelRenderer`, `SteeringWheelPacket`.
* `src/torsion_spring.rs` — `TorsionSpringBlock`, `TorsionSpringBlockEntity`, `TorsionSpringRenderer`.
* `src/link_receivers.rs` — `AbstractLinkedReceiverBlockEntity`, `DirectionalLinkedReceiver*`, `ModulatingLinkedReceiver*`, `ModulatingLinkVisual`, `ConfigureModulatingLinkedRecieverPacket`.
* `src/magnet.rs` — `RedstoneMagnetBlock`, `RedstoneMagnetBlockEntity`, `MagnetPair`, `MagnetMap`, `MagnetFieldParticle`.
* `src/portable_engine.rs` — `PortableEngineBlock`, `PortableEngineBlockEntity`, `PortableEngineRenderer`, `PortableEngineDisplaySource`.
* `src/handle.rs` — `HandleBlock`, `HandleBlockEntity`, `ClientHandleHandler`, `UpdatePlayerUsingHandlePacket`.
* `src/nameplate.rs` — `NameplateBlock`, `NameplateBlockEntity`, `NameplateRenderer`, `NameplateScreen`.
* `src/merging_glue.rs` — `MergingGlueBlock`, `MergingGlueBlockEntity`, `MergingGlueItemHandler`, `MergingGlueRenderer`, `PlaceMergingGluePacket`.
* `src/spring.rs` — `SpringBlock`, `SpringBlockEntity`, `SpringItem`, `SpringItemHandler`, `SpringRenderer`, `PlaceSpringPacket`.
* `src/swivel_bearing.rs` — `SwivelBearingBlock`, `SwivelBearingBlockEntity`, `SwivelBearingRenderer`, `SwivelBearingPlateBlock`, `SwivelBearingPlateBlockEntity`.
* `src/throttle_lever.rs` — `ThrottleLeverBlock`, `ThrottleLeverBlockEntity`, `ThrottleLeverHandler`, `ThrottleLeverRenderer`, `ThrottleLeverClientGripHandler`, `ThrottleLeverSignalPacket`.
* `src/altitude_sensor.rs` — `AltitudeSensorBlock`, `AltitudeSensorBlockEntity`, `AltitudeSensorRenderer`, `AltitudeSensorScreen`, `ConfigureAltitudeSensorPacket`, `AltitudeSensorDisplaySource`.
* `src/velocity_sensor.rs` — `VelocitySensorBlock`, `VelocitySensorBlockEntity`, `VelocitySensorRenderer`, `AbstractDirectionalAxisBlock`.
* `src/lasers.rs` — `LaserPointerBlock(Entity)`, `LaserPointerRenderer`, `LaserSensorBlock(Entity)`, `LaserSensorInteractorBehaviour`, `OpticalSensorBlock(Entity)`, `OpticalSensorRenderer`, `LaserBehaviour`, `AbstractLaserRenderer`, `SimColors`.
* `src/blend.rs` — поведение левититовой смеси в мире: `LevititeBlendLiquidBlock` и связанные с ней классы Create Aeronautics.
* `src/propeller_bearing.rs`, `src/slowdown.rs` — `PropellerBearingBlockEntity`, `GyroscopicPropellerBearingBlockEntity`, `PropellerBearingContraptionEntity`.
* `src/tab.rs` — вид вкладки: `SimulatedCreativeTab` Create Simulated.
* `src/sails.rs` — `SymmetricSailBlock` и `SymmetricSailPlacementHelper` Create Simulated.
* `src/transmission.rs` — `AnalogTransmissionBlock(Entity)` Create Simulated.
* `src/gearshift.rs` — `DirectionalGearshiftBlock(Entity)` и `DirectionalGearshiftRenderer` Create Simulated.
* `src/counters.rs` — `RedstoneAccumulatorBlock(Entity)`, `RedstoneInductorBlock(Entity)` Create Simulated.
* `src/borehead_bearing.rs`, `src/dig.rs` — `BoreheadBearingBlock(Entity)`, `BoreheadBearingContraption`, `BoreheadAttachedStorage`, `MultiMiningManager` Create Offroad.
* `src/auger.rs` — `AugerShaftBlock(Entity)`, `AugerCogBlock`, `AugerDistributor`, `AugerShaftRenderer` и миксины буров и пил Create Simulated.
* `src/docking_connector.rs` — `DockingConnectorBlock(Entity)`, `DockingConnectorPair`, `PairedDockingConnectorBlock`, `DockingConnectorRenderer`, `DockingConnector*Inventory`, `DockingConnectorTank`, `DockingConnectorDisplaySource` Create Simulated.
* `src/linked_typewriter.rs`, `src/typewriter_ui.rs`, `src/keys.rs` — `LinkedTypewriterBlock(Entity)`, `LinkedTypewriterEntries`, `LinkedTypewriterInteractionHandler`, `LinkedTypewriterItem*`, `LinkedTypewriterRenderer`, `LinkedTypewriterScreen`, `KeyEditorScreen`, `EntryModifierScreen` Create Simulated; `src/transmit.rs` — передача частот по образцу `RedstoneLinkNetworkHandler` Create.
* `src/rockcutting_wheel.rs` — `RockCuttingWheelBlock(Entity)`, `RockCuttingWheelActor`, `RockCuttingWheelRenderer` Create Offroad.
* `src/physics_staff.rs`, `src/staff_client.rs` — `PhysicsStaffItem`, `PhysicsStaffServerHandler`, `PhysicsStaffClientHandler`, `PhysicsStaffItemRenderer`, `PhysicsStaffRenderHandler`, `PhysicsBeam` Create Simulated.
* `src/plunger.rs`, `src/plunger_client.rs`, `src/goals.rs` — `PlungerLauncherItem`, `PlungerLauncherItemRenderer`, `LaunchedPlungerEntity`, `LaunchedPlungerEntityRenderer`, `LaunchedPlungerServerHandler`, `SimAdvancements` Create Simulated; `BacktankUtil`, `ShootableGadgetItemMethods`, `ShootableGadgetRenderHandler` Create.
* `src/{diagram,diagram_ui,diagram_view,forces}.rs`, `tools/gen_diagram.py` — схема конструкции: лист на стене, её
  окно, рисунок постройки, стрелки и виды сил (`DiagramEntity`, `DiagramScreen`, `DiagramStickyNote`, `ForceGroups`).
* `src/tips.rs` — `ItemDescription`, `KineticStats`, `TooltipHelper` Create; `KineticStatsMixin`, `BlockPropertiesTooltip` Create Simulated.
* `src/end_sea.rs` — `EndSeaPhysics` Create Simulated.
* `src/music.rs` — `CustomSituationalMusic`, `AeroSituationalMusic`, `MinecraftMixin` Create Aeronautics.
* `tools/gen_ponder.py`, `assets/physblock_aeronautics/ponder/` — обучающие сцены Create Simulated, Aeronautics и Offroad:
  шаги и отметки из `*Scenes`, `*PonderScenes`, `*PonderTags`, `BearingSlowdownController`. Постройки и тексты берутся
  из jar этих модов.
* `data/` — рецепты, теги и добыча тех же модов.

MIT License

Copyright (c) The Simulated Team / The Creators of Aeronautics

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Create

Код, перенесённый из Create (https://github.com/Creators-of-Create/Create): `RedstoneLinkNetworkHandler`
(`src/transmit.rs`), `BacktankUtil`, `ShootableGadgetItemMethods`, `ShootableGadgetRenderHandler`
(`src/plunger.rs`, `src/plunger_client.rs`), `ItemDescription`, `KineticStats`, `TooltipHelper` (`src/tips.rs`). Блоки
Aeronautics, Simulated и Offroad тоже построены на классах Create. Модели, текстуры, звуки и переводы Create
(All Rights Reserved) сюда не входят, игра берёт их из jar.

MIT License

Copyright (c) The Create Team / The Creators of Create

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Ponder / Catnip

`LerpedFloat` (`src/gas_fx.rs`) и устройство обучающих сцен (`tools/gen_ponder.py`) — по образцу
https://github.com/Creators-of-Create/Ponder.

MIT License

Copyright (c) 2022 The Create Team

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
