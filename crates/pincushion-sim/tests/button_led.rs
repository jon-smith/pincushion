use pincushion_sim::scenario;
use std::time::Duration;

#[test]
fn led_toggles_once_per_press_even_when_button_is_held() {
    let ms = Duration::from_millis;
    let changes = [(ms(5), true), (ms(30), false), (ms(40), true)];
    let ticks = scenario(ms(10), ms(50), &false, &changes).expect("ordered button changes");
    let mut held = false;
    let mut led = false;
    let output = ticks.map(|(at, &pressed)| {
        if pressed && !held {
            led = !led;
        }
        held = pressed;
        (at.as_millis(), led)
    });
    assert!(output.eq([(0, false), (10, true), (20, true), (30, true), (40, false)]));
}
