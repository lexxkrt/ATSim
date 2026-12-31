//! ATtiny2313: ядро, память, GPIO (PB/PD/PA), Timer0/Timer1, USART, прерывания
//! и пример «UART 9600 и мигание» с реальной прошивкой avr-gcc.

use atsim::app::session::bin_to_hex;
use atsim::avr::cpu::{Cpu, PinDrive};
use atsim::avr::Chip;
use atsim::schematic::*;
use atsim::sim::{RunStop, Sim};

const UART_HEX: &str = include_str!("../firmware/examples/tiny2313_uart.hex");

fn run(sim: &mut Sim, sch: &Schematic, cycles: u64) {
    let mut left = cycles;
    while left > 0 {
        let chunk = left.min(200_000);
        let stop = sim.run(sch, chunk, &std::collections::BTreeSet::new());
        assert_eq!(stop, RunStop::Budget);
        left -= chunk;
    }
}

fn cpu_with_program(words: &[u16]) -> Cpu {
    let mut cpu = Cpu::new(Chip::Attiny2313);
    let mut bytes = Vec::new();
    for w in words {
        bytes.push((*w & 0xFF) as u8);
        bytes.push((*w >> 8) as u8);
    }
    cpu.load_hex(&bin_to_hex(&bytes, 0)).expect("hex");
    cpu.reset();
    cpu
}

/// Программа: SEI; NOP; NOP; затем через каждое слово — «RJMP на себя» (в т. ч. в векторах).
fn irq_probe_program() -> Vec<u16> {
    let mut w = vec![0x9478u16, 0x0000, 0x0000];
    w.extend(std::iter::repeat(0xCFFFu16).take(24));
    w
}

#[test]
fn chip_info_and_pin_map() {
    let info = Chip::Attiny2313.info();
    assert_eq!(info.name, "ATtiny2313");
    assert_eq!(info.flash_bytes, 2048);
    assert_eq!(info.flash_words, 1024);
    assert_eq!(info.sram_size, 128);
    assert_eq!(info.eeprom_size, 128);
    assert_eq!(info.ramend, 0xDF);
    assert_eq!(info.default_clock, 1_000_000);

    let names = mcu_pin_names(Chip::Attiny2313);
    assert_eq!(names.len(), 20);
    assert_eq!(names[0], "PA2"); // RESET
    assert_eq!(names[1], "PD0"); // RXD
    assert_eq!(names[2], "PD1"); // TXD
    assert_eq!(names[9], "GND");
    assert_eq!(names[10], "PD6");
    assert_eq!((names[11], names[12], names[13]), ("PB0", "PB1", "PB2"));
    assert_eq!((names[16], names[17], names[18]), ("PB5", "PB6", "PB7")); // MOSI/MISO/SCK
    assert_eq!(names[19], "VCC");

    // GPIO: PB0..PB7 = 0..7, PD0..PD6 = 8..14, PA0..PA2 = 15..17.
    assert_eq!(mcu_gpio_index(Chip::Attiny2313, 11), Some(0)); // PB0
    assert_eq!(mcu_gpio_index(Chip::Attiny2313, 18), Some(7)); // PB7
    assert_eq!(mcu_gpio_index(Chip::Attiny2313, 1), Some(8)); // PD0
    assert_eq!(mcu_gpio_index(Chip::Attiny2313, 5), Some(10)); // PD2/INT0
    assert_eq!(mcu_gpio_index(Chip::Attiny2313, 10), Some(14)); // PD6
    assert_eq!(mcu_gpio_index(Chip::Attiny2313, 4), Some(15)); // PA0
    assert_eq!(mcu_gpio_index(Chip::Attiny2313, 3), Some(16)); // PA1
    assert_eq!(mcu_gpio_index(Chip::Attiny2313, 0), Some(17)); // PA2
    assert_eq!(mcu_gpio_index(Chip::Attiny2313, 9), None); // GND
    assert_eq!(mcu_gpio_index(Chip::Attiny2313, 19), None); // VCC
    // АЦП у ATtiny2313 нет.
    for pin in 0..20 {
        assert_eq!(mcu_adc_channel(Chip::Attiny2313, pin), None);
    }
    let cpu = Cpu::new(Chip::Attiny2313);
    assert_eq!(cpu.gpio.len(), 18);
    assert_eq!(cpu.gpio[0].name, "PB0");
    assert_eq!(cpu.gpio[8].name, "PD0");
    assert_eq!(cpu.gpio[17].name, "PA2");
    assert_eq!(cpu.data.len(), 0x60 + 128);
}

#[test]
fn gpio_ports_b_d_a_and_pin_toggle() {
    let mut cpu = Cpu::new(Chip::Attiny2313);
    // PB0 (gpio 0): DDRB = 0x01 (data 0x37), PORTB = 0x01 (0x38) → высокий уровень.
    cpu.mem_write(0x37, 0x01);
    cpu.mem_write(0x38, 0x01);
    assert_eq!(cpu.pin_drive(0), PinDrive::High);
    // Запись единицы в PINB (io 0x16 → data 0x36) переключает PORTB.
    cpu.mem_write(0x36, 0x01);
    assert_eq!(cpu.pin_drive(0), PinDrive::Low);
    cpu.mem_write(0x37, 0x00);
    cpu.mem_write(0x38, 0x01);
    assert_eq!(cpu.pin_drive(0), PinDrive::PullUp);

    // PD2 (gpio 10): DDRD = 0x04 (data 0x31), PORTD = 0x04 (0x32).
    cpu.mem_write(0x31, 0x04);
    cpu.mem_write(0x32, 0x04);
    assert_eq!(cpu.pin_drive(10), PinDrive::High);
    // PD1 (gpio 9) — вход High-Z.
    assert_eq!(cpu.pin_drive(9), PinDrive::HighZ);

    // PA1 (gpio 16): DDRA = 0x02 (data 0x3A), PORTA = 0x02 (0x3B).
    cpu.mem_write(0x3A, 0x02);
    cpu.mem_write(0x3B, 0x02);
    assert_eq!(cpu.pin_drive(16), PinDrive::High);
    assert_eq!(cpu.pin_drive(15), PinDrive::HighZ);
    assert_eq!(cpu.pin_drive(17), PinDrive::HighZ);

    // Входы с выводов: PD3 (gpio 11) и PA2 (gpio 17) читаются через PIND/PINA.
    let mut levels = vec![false; 18];
    levels[11] = true;
    levels[17] = true;
    levels[0] = true;
    cpu.apply_pin_levels(&levels);
    assert_eq!(cpu.mem_read(0x30) & 0x08, 0x08, "PIND: PD3 = 1");
    assert_eq!(cpu.mem_read(0x39) & 0x04, 0x04, "PINA: PA2 = 1");
    assert_eq!(cpu.mem_read(0x36) & 0x01, 0x01, "PINB: PB0 = 1");
}

#[test]
fn eeprom_uses_single_eear_register() {
    let mut cpu = Cpu::new(Chip::Attiny2313);
    assert_eq!(cpu.eeprom.len(), 128);
    // Адрес 0x55 (85) — в пределах 128 байт EEPROM, младшие 7 бит EEAR (data 0x3E).
    cpu.mem_write(0x3E, 0x55);
    cpu.mem_write(0x3D, 0xA7);
    cpu.mem_write(0x3C, 0x04); // EEMPE
    cpu.mem_write(0x3C, 0x02); // EEPE → запись
    assert_eq!(cpu.eeprom[0x55], 0xA7);
    // Чтение: EEAR = 0x55, EERE.
    cpu.mem_write(0x3D, 0x00);
    cpu.mem_write(0x3C, 0x01);
    assert_eq!(cpu.mem_read(0x3D), 0xA7);
    // У ATtiny2313 EEAR — один 8-битный регистр (data 0x3E): 0x7F адресует последнюю ячейку.
    cpu.mem_write(0x3E, 0x7F);
    cpu.mem_write(0x3D, 0x5A);
    cpu.mem_write(0x3C, 0x04);
    cpu.mem_write(0x3C, 0x02);
    assert_eq!(cpu.eeprom[0x7F], 0x5A);
}

#[test]
fn usart_register_map_and_data() {
    let mut cpu = Cpu::new(Chip::Attiny2313);
    // После сброса UCSRA.UDRE = 1.
    assert_eq!(cpu.mem_read(0x2B) & 0x20, 0x20);
    // UBRRH (io 0x02 → data 0x22) и UCSRC (io 0x03 → data 0x23) — отдельные регистры без URSEL.
    cpu.mem_write(0x22, 0x01);
    cpu.mem_write(0x23, 0x06);
    assert_eq!(cpu.mem_read(0x22), 0x01);
    assert_eq!(cpu.mem_read(0x23), 0x06);
    // Без TXEN запись UDR не попадает в журнал передачи.
    cpu.mem_write(0x2C, b'x');
    assert!(cpu.take_tx().is_empty());
    // UCSRB: TXEN | RXEN.
    cpu.mem_write(0x2A, 0x18);
    cpu.mem_write(0x2C, b'O');
    cpu.mem_write(0x2C, b'K');
    assert_eq!(cpu.take_tx(), b"OK");
    assert_eq!(cpu.mem_read(0x2B) & 0x60, 0x60, "UDRE и TXC после записи UDR");
    // Приём: push_rx → RXC, чтение UDR снимает флаг; следующий байт очереди
    // доставляется после выполнения очередной инструкции (push_rx вызывает deliver_rx).
    cpu.push_rx(b"h");
    assert_eq!(cpu.mem_read(0x2B) & 0x80, 0x80);
    assert_eq!(cpu.mem_read(0x2C), b'h');
    assert_eq!(cpu.mem_read(0x2B) & 0x80, 0);
    cpu.push_rx(b"i");
    assert_eq!(cpu.mem_read(0x2C), b'i');
    // Сброс сохраняет готовность USART (UDRE = 1).
    cpu.reset();
    assert_eq!(cpu.mem_read(0x2B) & 0x20, 0x20);
    assert_eq!(cpu.mem_read(0x2A), 0);
}

#[test]
fn clkpr_does_not_trigger_adc() {
    let mut cpu = Cpu::new(Chip::Attiny2313);
    // io 0x06 (data 0x26) у ATtiny2313 — CLKPR, а не ADCSRA: запись не запускает АЦП.
    cpu.mem_write(0x27, 0x20); // «ADMUX» — просто ячейка
    cpu.mem_write(0x26, 0x80 | 0x40 | 0x03);
    assert_eq!(cpu.mem_read(0x26), 0xC3);
    assert_eq!(cpu.mem_read(0x24), 0);
    assert_eq!(cpu.mem_read(0x25), 0);
}

#[test]
fn timer1_compare_match_irq_vector_4() {
    let mut cpu = cpu_with_program(&irq_probe_program());
    // Timer1 CTC (WGM12), TOP = OCR1A = 8, clk/1.
    cpu.mem_write(0x4A, 8); // OCR1AL
    cpu.mem_write(0x4B, 0); // OCR1AH
    cpu.mem_write(0x4F, 0x00); // TCCR1A
    cpu.mem_write(0x4E, 0x09); // TCCR1B: WGM12 | CS10
    cpu.mem_write(0x59, 0x40); // TIMSK: OCIE1A
    cpu.mem_write(0x58, 0xFF); // сброс флагов TIFR
    assert_eq!(cpu.mem_read(0x58) & 0x40, 0);
    cpu.step(); // SEI
    let mut hit = false;
    for _ in 0..40 {
        cpu.step();
        if cpu.pc == 4 {
            hit = true;
            break;
        }
    }
    assert!(hit, "прерывание TIMER1_COMPA (вектор 4), pc = {}", cpu.pc);
    assert_eq!(cpu.mem_read(0x58) & 0x40, 0, "OCF1A снят при входе в обработчик");
    assert_eq!(cpu.sreg & 0x80, 0, "I снят при входе в прерывание");
    // TCNT1 читается через io 0x2C/0x2D (data 0x4C/0x4D).
    cpu.mem_write(0x4C, 0x34);
    cpu.mem_write(0x4D, 0x12);
    assert_eq!(cpu.mem_read(0x4C), 0x34);
    assert_eq!(cpu.mem_read(0x4D), 0x12);
}

#[test]
fn timer0_compare_a_irq_vector_13() {
    let mut cpu = cpu_with_program(&irq_probe_program());
    // Timer0 CTC (WGM01), OCR0A = 5, clk/1.
    cpu.mem_write(0x50, 0x02); // TCCR0A: WGM01
    cpu.mem_write(0x56, 5); // OCR0A
    cpu.mem_write(0x53, 0x01); // TCCR0B: CS00
    cpu.mem_write(0x59, 0x01); // TIMSK: OCIE0A
    cpu.mem_write(0x58, 0xFF);
    cpu.step(); // SEI
    let mut hit = false;
    for _ in 0..30 {
        cpu.step();
        if cpu.pc == 13 {
            hit = true;
            break;
        }
    }
    assert!(hit, "прерывание TIMER0_COMPA (вектор 13), pc = {}", cpu.pc);
    assert_eq!(cpu.mem_read(0x58) & 0x01, 0, "OCF0A (бит 0 TIFR) снят");
}

#[test]
fn timer0_overflow_flag_bit1_and_vector_6() {
    let mut cpu = cpu_with_program(&irq_probe_program());
    // Timer0 normal, clk/1: переполнение через 256 тактов.
    cpu.mem_write(0x50, 0x00); // TCCR0A
    cpu.mem_write(0x53, 0x01); // TCCR0B: CS00
    cpu.mem_write(0x59, 0x02); // TIMSK: TOIE0
    cpu.mem_write(0x58, 0xFF);
    cpu.step(); // SEI
    let mut hit = false;
    for _ in 0..300 {
        cpu.step();
        if cpu.pc == 6 {
            hit = true;
            break;
        }
    }
    assert!(hit, "прерывание TIMER0_OVF (вектор 6), pc = {}", cpu.pc);
    assert_eq!(cpu.mem_read(0x58) & 0x02, 0, "TOV0 (бит 1 TIFR) снят");
}

#[test]
fn external_interrupts_and_pcint_flags() {
    let mut cpu = Cpu::new(Chip::Attiny2313);
    // INT0 (PD2 = gpio 10) по спадающему фронту (ISC01:0 = 10), INT1 (PD3 = gpio 11) по любому изменению.
    cpu.mem_write(0x55, 0x02 | (0x01 << 2)); // MCUCR
    cpu.mem_write(0x5B, 0x40 | 0x80 | 0x20); // GIMSK: INT0 | INT1 | PCIE
    cpu.mem_write(0x40, 1 << 2); // PCMSK: PCINT2 (PB2 = gpio 2)
    let mut levels = vec![false; 18];
    levels[10] = true; // PD2 = 1
    levels[11] = false; // PD3 = 0
    levels[2] = false; // PB2 = 0
    cpu.apply_pin_levels(&levels);
    // Сброс флагов, появившихся от начальных уровней (ISC=10 не должен срабатывать на фронт 0→1).
    cpu.mem_write(0x5A, 0xFF);
    assert_eq!(cpu.mem_read(0x5A) & 0xE0, 0);
    // Спад на PD2 → INTF0; изменение на PD3 → INTF1; изменение PB2 → PCIF.
    levels[10] = false;
    levels[11] = true;
    levels[2] = true;
    cpu.apply_pin_levels(&levels);
    let gifr = cpu.mem_read(0x5A);
    assert_eq!(gifr & 0x40, 0x40, "INTF0 по спаду PD2");
    assert_eq!(gifr & 0x80, 0x80, "INTF1 по изменению PD3");
    assert_eq!(gifr & 0x20, 0x20, "PCIF по изменению PB2");
    // Сброс флагов записью единиц.
    cpu.mem_write(0x5A, 0xE0);
    assert_eq!(cpu.mem_read(0x5A) & 0xE0, 0);
    // PCMSK не маскирует PB3 — изменение PB3 не ставит PCIF.
    levels[3] = true;
    cpu.apply_pin_levels(&levels);
    assert_eq!(cpu.mem_read(0x5A) & 0x20, 0, "PB3 не в PCMSK");
}

#[test]
fn uart_example_flashes_led_prints_and_echoes() {
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny2313 }, [140.0, 120.0]);
    let led = sch.add_component(CompKind::Led { color: [230, 70, 50] }, [370.0, 200.0]);
    // PB0 (вывод 12) → анод LED; катод → GND (вывод 10).
    assert!(sch.add_wire(PinRef { comp: mcu, pin: 11 }, PinRef { comp: led, pin: 0 }));
    assert!(sch.add_wire(PinRef { comp: led, pin: 1 }, PinRef { comp: mcu, pin: 9 }));
    sch.clock_hz = 8_000_000;
    let mut sim = Sim::new(Chip::Attiny2313, 8_000_000);
    sim.load_hex(UART_HEX).expect("hex");
    sim.sync(&sch);
    assert_eq!(sim.short_count, 0, "{:?}", sim.warnings);

    // 0,60 с: 16 переполнений Timer0 (16 * 32,768 мс = 0,524 с) → PB0 = 1, строка «tick 1».
    run(&mut sim, &sch, 4_800_000);
    assert_eq!(sim.led_on.get(&led).copied(), Some(true), "светодиод зажёгся после 16 переполнений Timer0");
    let text = sim.uart_text();
    assert!(text.contains("ATSim ATtiny2313: tick 1\r\n"), "UART: {:?}", text);

    // Ещё 0,55 с (всего ~1,15 с): второе переключение → PB0 = 0, «tick 2».
    run(&mut sim, &sch, 4_400_000);
    assert_eq!(sim.led_on.get(&led).copied(), Some(false), "светодиод погас");
    let text = sim.uart_text();
    assert!(text.contains("ATSim ATtiny2313: tick 2\r\n"), "UART: {:?}", text);

    // Эхо: принятые байты возвращаются в USART.
    sim.send_uart(b"ping");
    run(&mut sim, &sch, 200_000);
    let text = sim.uart_text();
    assert!(text.contains("ping"), "эхо принятых байтов, UART: {:?}", text);
    assert_eq!(sim.uart_text().matches("ping").count(), 1, "эхо приходит один раз");
}
