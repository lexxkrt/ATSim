use atsim::avr::cpu::Cpu;
use atsim::avr::Chip;

const BLINK: &str = include_str!("../firmware/examples/tiny13_blink.hex");
const BUTTON: &str = include_str!("../firmware/examples/tiny13_button_relay.hex");

fn run_for(cpu: &mut Cpu, cycles: u64) {
    let target = cpu.cycles + cycles;
    while cpu.cycles < target {
        cpu.step();
    }
}

#[test]
fn tiny13_blink_toggles_pb0() {
    let mut cpu = Cpu::new(Chip::Attiny13);
    cpu.load_hex(BLINK).expect("hex");
    cpu.reset();
    assert_eq!(cpu.data[0x38] & 1, 0);
    // переполнение Timer0 при clk/1024 на 1.2 МГц: 256*1024/1.2e6 = 218.45 мс
    run_for(&mut cpu, 20_000);
    assert_eq!(cpu.data[0x37] & 1, 1, "DDRB0 should be output");
    run_for(&mut cpu, 130_000);
    assert_eq!(cpu.data[0x38] & 1, 0);
    run_for(&mut cpu, 130_000);
    assert_eq!(cpu.data[0x38] & 1, 1, "PB0 should be set after first overflow");
    run_for(&mut cpu, 265_000);
    assert_eq!(cpu.data[0x38] & 1, 0, "PB0 should be cleared after second overflow");
}

#[test]
fn tiny13_button_toggles_relay_and_led() {
    let mut cpu = Cpu::new(Chip::Attiny13);
    cpu.load_hex(BUTTON).expect("hex");
    cpu.reset();
    // PB1 подтянут к питанию => кнопка отпущена
    let mut levels = vec![false; 6];
    levels[1] = true;
    cpu.apply_pin_levels(&levels);
    run_for(&mut cpu, 100_000);
    assert_eq!(cpu.data[0x38] & 0b101, 0, "реле и LED выключены");

    // нажимаем кнопку (PB1 -> GND) и держим
    levels[1] = false;
    cpu.apply_pin_levels(&levels);
    run_for(&mut cpu, 40_000); // > 25 мс антидребезга
    assert_eq!(cpu.data[0x38] & 0b101, 0b101, "реле и LED включены");
    // отпускаем
    levels[1] = true;
    cpu.apply_pin_levels(&levels);
    run_for(&mut cpu, 60_000);
    assert_eq!(cpu.data[0x38] & 0b101, 0b101, "состояние сохраняется");
    // нажимаем снова
    levels[1] = false;
    cpu.apply_pin_levels(&levels);
    run_for(&mut cpu, 40_000);
    assert_eq!(cpu.data[0x38] & 0b101, 0, "реле и LED выключены");
}
