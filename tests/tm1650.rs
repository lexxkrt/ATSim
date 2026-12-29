//! TM1650 (индикатор 4×8 с точками + клавиатура 4×7), прямой 4-разрядный
//! 7-сегментный индикатор (общий катод / общий анод) и матричная клавиатура.

use atsim::avr::Chip;
use atsim::devices::Tm1650;
use atsim::schematic::*;
use atsim::sim::Sim;

// ---------------------------------------------------------------------------
// 1. Декодер TM1650 на уровне линий SCL/SDA (без МК)
// ---------------------------------------------------------------------------

struct TmBus {
    dev: Tm1650,
    scl: bool,
    sda_low: bool,
}

impl TmBus {
    fn new() -> Self {
        Self {
            dev: Tm1650::new(),
            scl: true,
            sda_low: false,
        }
    }
    fn apply(&mut self) {
        let ext_scl = self.scl;
        let ext_sda = !self.sda_low; // мастер отпустил — подтяжка к питанию
        self.dev.update(ext_scl, ext_sda);
    }
    fn line(&mut self, scl: bool, sda_low: bool) {
        self.scl = scl;
        self.sda_low = sda_low;
        self.apply();
    }
    fn start(&mut self) {
        self.line(true, false);
        self.line(true, true); // SDA падает при высоком SCL
        self.line(false, true);
    }
    fn stop(&mut self) {
        self.line(false, true);
        self.line(true, true); // SCL растёт, SDA ещё низко
        self.line(true, false); // SDA растёт при высоком SCL — STOP
    }
    fn write_byte(&mut self, b: u8) -> bool {
        for i in (0..8).rev() {
            let bit = (b >> i) & 1 != 0;
            self.line(false, !bit);
            self.line(true, !bit);
        }
        // ACK: мастер отпускает SDA и даёт 9-й такт.
        self.line(false, false);
        self.line(true, false);
        let ack = self.dev.pull_sda_low();
        self.line(false, false);
        ack
    }
    fn read_byte(&mut self) -> u8 {
        // SDA отпущен, SCL низко после команды чтения.
        let mut v = 0u8;
        for _ in 0..8 {
            self.line(false, false);
            self.line(true, false);
            let low = self.dev.pull_sda_low();
            v = (v << 1) | if low { 0 } else { 1 };
        }
        // 9-й такт — NACK от мастера.
        self.line(false, false);
        self.line(true, false);
        self.line(false, false);
        v
    }
    fn write_ctrl(&mut self, ctrl: u8) {
        self.start();
        assert!(self.write_byte(0x48), "ACK команды управления");
        assert!(self.write_byte(ctrl), "ACK байта управления");
        self.stop();
    }
    fn write_digit(&mut self, d: usize, seg: u8) {
        self.start();
        assert!(self.write_byte(0x68 + 2 * d as u8), "ACK адреса DIG{}", d + 1);
        assert!(self.write_byte(seg), "ACK данных DIG{}", d + 1);
        self.stop();
    }
    fn read_key(&mut self) -> u8 {
        self.start();
        assert!(self.write_byte(0x4F), "ACK команды чтения клавиши");
        let v = self.read_byte();
        self.stop();
        v
    }
}

#[test]
fn tm1650_protocol_display_and_keys() {
    let mut bus = TmBus::new();
    bus.line(true, false);
    assert_eq!(bus.dev.text(), "");
    assert!(!bus.dev.display_on());

    // Данные можно записать и до включения — они не видны.
    bus.write_digit(0, 0x06); // 1
    bus.write_digit(1, 0x5B); // 2
    bus.write_digit(2, 0x4F); // 3
    bus.write_digit(3, 0x66); // 4
    assert_eq!(bus.dev.ram, [0x06, 0x5B, 0x4F, 0x66]);
    assert_eq!(bus.dev.segments(), [0, 0, 0, 0], "дисплей выключен");

    // Управление: яркость 4 (код 4), 8 сегментов, включить: 0x41.
    bus.write_ctrl(0x41);
    assert!(bus.dev.display_on());
    assert_eq!(bus.dev.bright_level(), 4);
    assert!(!bus.dev.seg7());
    assert_eq!(bus.dev.text(), "1234");
    assert_eq!(bus.dev.segments(), [0x06, 0x5B, 0x4F, 0x66]);

    // Десятичные точки (бит 7): «1.23.4».
    bus.write_digit(0, 0x86);
    bus.write_digit(2, 0xCF);
    assert_eq!(bus.dev.text(), "1.23.4");
    assert_eq!(bus.dev.segments()[0], 0x86);
    assert_eq!(bus.dev.segments()[2], 0xCF);

    // Максимальная яркость — код 0 в битах 6…4.
    bus.write_ctrl(0x01);
    assert_eq!(bus.dev.bright_level(), 8);

    // Режим 7 сегментов (бит 3): точки горят постоянно, даже если в RAM их нет.
    bus.write_digit(0, 0x06);
    bus.write_digit(2, 0x4F);
    bus.write_ctrl(0x09); // 7 сегментов, вкл (яркость 8)
    assert!(bus.dev.seg7());
    let segs = bus.dev.segments();
    assert_eq!(segs[0], 0x86);
    assert_eq!(segs[1], 0xDB);
    assert_eq!(segs[2], 0xCF);

    // Ожидание (standby, бит 2) гасит индикатор.
    bus.write_ctrl(0x45);
    assert!(bus.dev.standby());
    assert!(!bus.dev.display_on());
    assert_eq!(bus.dev.segments(), [0, 0, 0, 0]);
    bus.write_ctrl(0x41);

    // Клавиатура: чтение кода командой 0x4F.
    assert_eq!(bus.read_key(), 0x2E, "после сброса — 0x2E");
    bus.dev.set_key(1, 2, true); // KI2, DIG3 → 0x4E
    assert_eq!(bus.read_key(), 0x4E);
    assert_eq!(bus.dev.pressed_code(), Some(0x4E));

    // Команда 0x49 — тоже чтение клавиши.
    bus.start();
    assert!(bus.write_byte(0x49));
    let v = bus.read_byte();
    bus.stop();
    assert_eq!(v, 0x4E);

    // Отпускание: бит 6 сбрасывается (0x4E → 0x0E).
    bus.dev.set_key(1, 2, false);
    assert_eq!(bus.read_key(), 0x0E);

    // Верхний ряд: DIG1, KI7 → 0x74; отпускание → 0x34.
    bus.dev.set_key(6, 0, true);
    assert_eq!(bus.read_key(), 0x74);
    bus.dev.set_key(6, 0, false);
    assert_eq!(bus.read_key(), 0x34);

    assert!(bus.dev.bytes_rx >= 20, "принято байт: {}", bus.dev.bytes_rx);
    assert!(bus.dev.transactions >= 10, "транзакций: {}", bus.dev.transactions);
}

// ---------------------------------------------------------------------------
// 2. TM1650 через реальные выводы МК (ATtiny13, программный SCL/SDA)
// ---------------------------------------------------------------------------

const DDRB: usize = 0x37;
const PORTB: usize = 0x38;
const PINB: usize = 0x36;

struct Bench {
    sch: Schematic,
    sim: Sim,
    tm: u32,
}

impl Bench {
    fn new() -> Self {
        let mut sch = Schematic::default();
        let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
        let tm = sch.add_component(CompKind::Tm1650 { keyboard: true }, [300.0, 100.0]);
        // SCL → PB0, SDA → PB1, питание модуля.
        assert!(sch.add_wire(PinRef { comp: tm, pin: TM1650_SCL }, PinRef { comp: mcu, pin: 4 }));
        assert!(sch.add_wire(PinRef { comp: tm, pin: TM1650_SDA }, PinRef { comp: mcu, pin: 5 }));
        assert!(sch.add_wire(PinRef { comp: tm, pin: TM1650_VCC }, PinRef { comp: mcu, pin: 7 }));
        assert!(sch.add_wire(PinRef { comp: tm, pin: TM1650_GND }, PinRef { comp: mcu, pin: 3 }));
        let mut sim = Sim::new(Chip::Attiny13, 1_200_000);
        sim.sync(&sch);
        Bench { sch, sim, tm }
    }
    /// PB0 — выход (SCL); PB1 — выход-ноль (SDA=0) или высокоимпедансный вход (SDA=1).
    fn set(&mut self, scl: bool, sda_pull_low: bool) {
        self.sim.cpu.data[DDRB] = 0x01 | if sda_pull_low { 0x02 } else { 0x00 };
        self.sim.cpu.data[PORTB] = if scl { 0x01 } else { 0x00 };
        self.sim.sync(&self.sch);
    }
    fn sda_level(&self) -> bool {
        self.sim.cpu.data[PINB] & 0x02 != 0
    }
    fn start(&mut self) {
        self.set(true, false);
        self.set(true, true);
        self.set(false, true);
    }
    fn stop(&mut self) {
        self.set(false, true);
        self.set(true, true);
        self.set(true, false);
        self.set(false, false);
    }
    fn write_byte(&mut self, b: u8) -> bool {
        for i in (0..8).rev() {
            let bit = (b >> i) & 1 != 0;
            self.set(false, !bit);
            self.set(true, !bit);
        }
        self.set(false, false);
        self.set(true, false);
        let ack = !self.sda_level();
        self.set(false, false);
        ack
    }
    fn read_byte(&mut self) -> u8 {
        let mut v = 0u8;
        for _ in 0..8 {
            self.set(false, false);
            self.set(true, false);
            v = (v << 1) | if self.sda_level() { 1 } else { 0 };
        }
        self.set(false, false);
        self.set(true, false);
        self.set(false, false);
        v
    }
    fn write_ctrl(&mut self, ctrl: u8) {
        self.start();
        assert!(self.write_byte(0x48), "ACK 0x48");
        assert!(self.write_byte(ctrl), "ACK управления");
        self.stop();
    }
    fn write_digit(&mut self, d: usize, seg: u8) {
        self.start();
        assert!(self.write_byte(0x68 + 2 * d as u8), "ACK адреса DIG{}", d + 1);
        assert!(self.write_byte(seg), "ACK данных DIG{}", d + 1);
        self.stop();
    }
    fn read_key(&mut self) -> u8 {
        self.start();
        assert!(self.write_byte(0x4F), "ACK 0x4F");
        let v = self.read_byte();
        self.stop();
        v
    }
}

#[test]
fn tm1650_on_mcu_gpio_and_keyboard() {
    let mut b = Bench::new();
    b.set(true, false);
    // «12.3»: включение (яркость 4, 8 сегментов) и запись разрядов.
    b.write_ctrl(0x41);
    b.write_digit(0, 0x06); // 1
    b.write_digit(1, 0xDB); // 2.
    b.write_digit(2, 0x4F); // 3
    b.write_digit(3, 0x00);
    {
        let t = b.sim.tm1650.get(&b.tm).expect("TM1650");
        assert!(t.display_on());
        assert_eq!(t.text(), "12.3");
        assert_eq!(t.bright_level(), 4);
        assert_eq!(t.bytes_rx, 10, "5 транзакций по 2 байта");
        assert_eq!(t.transactions, 5);
    }
    assert_eq!(
        b.sim.seg_display.get(&b.tm).copied(),
        Some([0x06, 0xDB, 0x4F, 0x00])
    );
    assert!(b.sim.short_count == 0, "{:?}", b.sim.warnings);

    // Клавиатура: нажата KI3 / DIG2 → 0x44 + 8·2 + 1 = 0x55.
    b.sim.set_tm1650_key(b.tm, 2, 1, true);
    assert_eq!(b.read_key(), 0x55);
    b.sim.set_tm1650_key(b.tm, 2, 1, false);
    assert_eq!(b.read_key(), 0x15);

    // Выключение индикатора (бит 0 = 0) — сегменты гаснут.
    b.write_ctrl(0x40);
    assert_eq!(
        b.sim.seg_display.get(&b.tm).copied(),
        Some([0, 0, 0, 0])
    );
    // Сброс МК отпускает клавиши и гасит модуль.
    b.sim.set_tm1650_key(b.tm, 0, 0, true);
    b.sim.reset();
    b.sim.sync(&b.sch);
    let t = b.sim.tm1650.get(&b.tm).unwrap();
    assert!(t.pressed_code().is_none());
    assert_eq!(t.key_data(), 0x2E);
    assert_eq!(t.ram, [0; 4]);
}

// ---------------------------------------------------------------------------
// 3. Прямой 4-разрядный 7-сегментный индикатор: общий катод и общий анод
// ---------------------------------------------------------------------------

#[test]
fn seg_display_common_cathode_and_anode() {
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Atmega8 }, [100.0, 100.0]);
    let disp = sch.add_component(CompKind::SegDisplay { common_anode: false }, [400.0, 100.0]);
    // A..G, DP → PD0..PD7 (DIP-выводы ATmega8: PD0=1, PD1=2, PD2=3, PD3=4, PD4=5, PD5=10, PD6=11, PD7=12).
    let seg_mcu_pins = [1usize, 2, 3, 4, 5, 10, 11, 12];
    for (s, &mp) in seg_mcu_pins.iter().enumerate() {
        assert!(sch.add_wire(PinRef { comp: disp, pin: s }, PinRef { comp: mcu, pin: mp }));
    }
    // DIG1..DIG4 → PC0..PC3 (DIP-выводы 22..25).
    for d in 0..4 {
        assert!(sch.add_wire(
            PinRef { comp: mcu, pin: 22 + d },
            PinRef { comp: disp, pin: SEG_DIG[d] }
        ));
    }
    let mut sim = Sim::new(Chip::Atmega8, 8_000_000);
    const DDRD: usize = 0x31;
    const PORTD: usize = 0x32;
    const DDRC: usize = 0x34;
    const PORTC: usize = 0x35;
    sim.cpu.data[DDRD] = 0xFF; // сегменты — выходы
    sim.cpu.data[DDRC] = 0x0F; // разряды — выходы

    // Общий катод: DIG3 притянут к земле (PC2 = 0), на сегментах «2» (0x5B).
    sim.cpu.data[PORTD] = 0x5B;
    sim.cpu.data[PORTC] = 0x0B;
    sim.sync(&sch);
    assert_eq!(sim.seg_display.get(&disp).copied(), Some([0, 0, 0x5B, 0]));

    // Другой разряд: «1.» (0x86) на DIG2 (PC1 = 0).
    sim.cpu.data[PORTD] = 0x86;
    sim.cpu.data[PORTC] = 0x0D;
    sim.sync(&sch);
    assert_eq!(sim.seg_display.get(&disp).copied(), Some([0, 0x86, 0, 0]));

    // Переключаем в свойствах на общий анод.
    if let Some(c) = sch.comp_mut(disp) {
        c.kind = CompKind::SegDisplay { common_anode: true };
    }
    sch.touch();
    // Общий анод: DIG2 = высокий (PC1 = 1), сегменты — активный ноль: «4» = инверсия 0x66.
    sim.cpu.data[PORTD] = !0x66u8;
    sim.cpu.data[PORTC] = 0x02;
    sim.sync(&sch);
    assert_eq!(sim.seg_display.get(&disp).copied(), Some([0, 0x66, 0, 0]));

    // Все общие аноды высокие — «4» горит во всех четырёх разрядах.
    sim.cpu.data[PORTC] = 0x0F;
    sim.sync(&sch);
    assert_eq!(sim.seg_display.get(&disp).copied(), Some([0x66; 4]));

    // Если сегментные выводы не управляются (входы), индикатор не горит.
    sim.cpu.data[DDRD] = 0x00;
    sim.cpu.data[PORTD] = 0x00;
    sim.sync(&sch);
    assert_eq!(sim.seg_display.get(&disp).copied(), Some([0; 4]));
}

// ---------------------------------------------------------------------------
// 4. Матричная клавиатура
// ---------------------------------------------------------------------------

#[test]
fn new_components_roundtrip_json() {
    let mut s = Schematic::default();
    s.add_component(CompKind::SegDisplay { common_anode: true }, [10.0, 20.0]);
    s.add_component(CompKind::Tm1650 { keyboard: true }, [200.0, 20.0]);
    s.add_component(CompKind::Keyboard { rows: 3, cols: 5 }, [400.0, 20.0]);
    let json = Project::new(s).to_json();
    let p = Project::from_json(&json).expect("проект читается");
    assert_eq!(
        p.schematic.components[0].kind,
        CompKind::SegDisplay { common_anode: true }
    );
    assert_eq!(
        p.schematic.components[1].kind,
        CompKind::Tm1650 { keyboard: true }
    );
    assert_eq!(
        p.schematic.components[2].kind,
        CompKind::Keyboard { rows: 3, cols: 5 }
    );
    let labels: Vec<&str> = p.schematic.components.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, vec!["HG1", "DA1", "KB1"]);
}

#[test]
fn keyboard_matrix_keys_and_resize() {
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
    let kb = sch.add_component(CompKind::Keyboard { rows: 2, cols: 2 }, [300.0, 100.0]);
    // Выводы: R1=0, R2=1, C1=2, C2=3. R1 → PB0 (вывод 5 МК), C1 → PB1 (вывод 6 МК).
    assert!(sch.add_wire(PinRef { comp: kb, pin: 0 }, PinRef { comp: mcu, pin: 4 }));
    assert!(sch.add_wire(PinRef { comp: kb, pin: 2 }, PinRef { comp: mcu, pin: 5 }));
    let mut sim = Sim::new(Chip::Attiny13, 1_200_000);
    sim.cpu.data[DDRB] = 0x01; // PB0 — выход
    sim.cpu.data[PORTB] = 0x02; // PB0 = 0, на PB1 внутренняя подтяжка
    sim.sync(&sch);
    assert!(
        sim.cpu.data[PINB] & 0x02 != 0,
        "PB1 подтянут к питанию: {:02X}",
        sim.cpu.data[PINB]
    );

    // Нажата клавиша 1.2 (R1–C2) — на PB1 не влияет.
    sim.set_keyboard_key(&sch, kb, 0, 1, true);
    assert!(sim.cpu.data[PINB] & 0x02 != 0);
    sim.set_keyboard_key(&sch, kb, 0, 1, false);

    // Нажата клавиша 1.1 — R1 (PB0 = 0) замыкается на C1 (PB1).
    sim.set_keyboard_key(&sch, kb, 0, 0, true);
    assert!(
        sim.cpu.data[PINB] & 0x02 == 0,
        "PB1 притянут к земле через клавишу: {:02X}",
        sim.cpu.data[PINB]
    );
    let sig = sim.pin_signals(&sch);
    assert!(sig[&(mcu, 5)].low_drive && !sig[&(mcu, 5)].level);
    assert_eq!(sim.kb_pressed.len(), 1);

    sim.set_keyboard_key(&sch, kb, 0, 0, false);
    assert!(
        sim.cpu.data[PINB] & 0x02 != 0,
        "клавиша отпущена — снова подтяжка"
    );

    // Уменьшение матрицы до 1×1: вывод C1 (индекс 2) исчезает, его провод удаляется.
    let before = sch.wires.len();
    if let Some(c) = sch.comp_mut(kb) {
        c.kind = CompKind::Keyboard { rows: 1, cols: 1 };
    }
    sch.drop_invalid_wires();
    sch.touch();
    assert_eq!(sch.wires.len(), before - 1, "провод от исчезнувшего вывода удалён");
    assert_eq!(sch.layout(sch.comp(kb).unwrap()).pins.len(), 2);
    let names: Vec<String> = sch
        .layout(sch.comp(kb).unwrap())
        .pins
        .iter()
        .map(|p| p.name.clone())
        .collect();
    assert_eq!(names, vec!["R1".to_string(), "C1".to_string()]);
    sim.release_all_buttons(&sch);
    sim.sync(&sch);
    assert!(sim.kb_pressed.is_empty());
}
