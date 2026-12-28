# Hardware assumptions

No hardware configuration has been verified in this repository.

| Item | Provisional direction | Confirm before integration |
| --- | --- | --- |
| MCU | RP2350, ARM target | Exact board/revision, flash layout, boot and upload method |
| Sensor | SCD41 | Exact breakout, driver compatibility, measurement mode and timing |
| Display | Monochrome e-ink; 400 × 300 desktop preview | Exact module/controller revision, dimensions, orientation, refresh support |
| History | Bounded RAM history plus persistence | Retention, sample interval, flash allocation and write budget |
| Time | Elapsed time for simulation and sampling | Behaviour across restart; whether persistent wall-clock time needs an RTC |
| Power | USB initially; rechargeable operation later | Board-specific power configuration and measured consumption |

The linked planning conversation provides project context, not verified component
specifications. Confirm driver support and hardware details against primary
documentation when selecting the actual components. Record confirmed choices here.

Sensor accuracy, bus behaviour, display ghosting/refresh timing, flash durability,
and battery runtime require hardware validation.
