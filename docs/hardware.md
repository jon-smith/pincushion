# Hardware assumptions

Record exact part numbers and revisions when confirmed.

| Item | Provisional direction | Confirm before integration |
| --- | --- | --- |
| MCU | RP2350, ARM target | Exact board/revision, flash layout, boot and upload method |
| Sensor | SCD41 | Breakout, driver compatibility, bus behaviour, measurement timing and accuracy |
| Display | Monochrome 400 × 300 e-ink | Module/controller revision, orientation, refresh timing and ghosting |
| History | Bounded RAM history plus persistence | Retention, sample interval, flash allocation and endurance |
| Time | Elapsed time for simulation and sampling | Behaviour across restart; whether persistent wall-clock time needs an RTC |
| Power | USB first, rechargeable later | Board power configuration, measured consumption and battery runtime |
