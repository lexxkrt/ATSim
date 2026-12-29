//! DS1307 на «программном» I2C (бит-бэнг на выводах GPIO): ATtiny13 + DS1307.
//! Проверяются: запись/чтение времени, переключение на чтение через повторный START,
//! перенос даты через сутки, ОЗУ, NACK при чужом адресе и выход SQW/OUT.

use atsim::avr::Chip;
use atsim::schematic::*;
use atsim::sim::Sim;

const CLOCK: u32 = 1_200_000;

struct Rig {
    sch: Schematic,
    sim: Sim,
    mcu: u32,
    rtc: u32,
}

impl Rig {
    fn new() -> Self {
        let mut sch = Schematic::default();
        let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
        let rtc = sch.add_component(CompKind::Ds1307, [360.0, 100.0]);
        let m = |pin: usize| PinRef { comp: mcu, pin };
        // DS1307: SDA — PB1 (вывод 6), SCL — PB0 (вывод 5), VCC — VCC, GND — GND
        assert!(sch.add_wire(PinRef { comp: rtc, pin: DS1307_SDA }, m(5)));
        assert!(sch.add_wire(PinRef { comp: rtc, pin: DS1307_SCL }, m(4)));
        assert!(sch.add_wire(PinRef { comp: rtc, pin: DS1307_VCC }, m(7)));
        assert!(sch.add_wire(PinRef { comp: rtc, pin: DS1307_GND }, m(3)));
        sch.clock_hz = CLOCK;
        let mut sim = Sim::new(Chip::Attiny13, CLOCK);
        sim.sync(&sch);
        Rig { sch, sim, mcu, rtc }
    }

    // Открытый коллектор: 1 — отпустить линию (DDR=0, подтяжка на DS1307), 0 — притянуть к земле.
    fn set_scl(&mut self, high: bool) {
        let (ddr, port) = (0x37usize, 0x38usize);
        let m = 1u8 << 0; // PB0
        if high {
            self.sim.cpu.data[ddr] &= !m;
        } else {
            self.sim.cpu.data[port] &= !m;
            self.sim.cpu.data[ddr] |= m;
        }
        self.sim.cpu.cycles += 200;
        self.sim.sync(&self.sch);
    }

    fn set_sda(&mut self, high: bool) {
        let (ddr, port) = (0x37usize, 0x38usize);
        let m = 1u8 << 1; // PB1
        if high {
            self.sim.cpu.data[ddr] &= !m;
        } else {
            self.sim.cpu.data[port] &= !m;
            self.sim.cpu.data[ddr] |= m;
        }
        self.sim.cpu.cycles += 200;
        self.sim.sync(&self.sch);
    }

    fn sda_level(&self) -> bool {
        self.sim
            .pin_signals(&self.sch)
            .get(&(self.mcu, 5))
            .map_or(false, |s| s.level)
    }

    fn scl_level(&self) -> bool {
        self.sim
            .pin_signals(&self.sch)
            .get(&(self.mcu, 4))
            .map_or(false, |s| s.level)
    }

    fn start(&mut self) {
        self.set_sda(true);
        self.set_scl(true);
        self.set_sda(false); // START: SDA падает при высоком SCL
        self.set_scl(false);
    }

    fn stop(&mut self) {
        self.set_scl(false);
        self.set_sda(false);
        self.set_scl(true);
        self.set_sda(true); // STOP: SDA растёт при высоком SCL
    }

    fn write_bit(&mut self, b: bool) {
        self.set_scl(false);
        self.set_sda(b);
        self.set_scl(true);
        self.set_scl(false);
    }

    fn read_bit(&mut self) -> bool {
        self.set_scl(false);
        self.set_sda(true); // отпускаем SDA — читает устройство
        self.set_scl(true);
        let v = self.sda_level();
        self.set_scl(false);
        v
    }

    /// Передать байт; возвращает true, если устройство ответило ACK.
    fn write_byte(&mut self, v: u8) -> bool {
        for i in 0..8 {
            self.write_bit((v >> (7 - i)) & 1 != 0);
        }
        // девятый такт: отпускаем SDA и проверяем, что устройство притянуло её к земле
        self.set_scl(false);
        self.set_sda(true);
        self.set_scl(true);
        let ack = !self.sda_level();
        self.set_scl(false);
        ack
    }

    fn read_byte(&mut self, ack: bool) -> u8 {
        let mut v = 0u8;
        for _ in 0..8 {
            v = (v << 1) | (self.read_bit() as u8);
        }
        // бит подтверждения от мастера: ACK = притянуть SDA к земле
        self.set_scl(false);
        self.set_sda(!ack);
        self.set_scl(true);
        self.set_scl(false);
        self.set_sda(true);
        v
    }

    fn write_regs(&mut self, ptr: u8, data: &[u8]) {
        self.start();
        assert!(self.write_byte(0xD0), "SLA+W ACK");
        assert!(self.write_byte(ptr), "указатель ACK");
        for &b in data {
            assert!(self.write_byte(b), "байт данных ACK");
        }
        self.stop();
    }

    fn read_regs(&mut self, ptr: u8, len: usize) -> Vec<u8> {
        self.start();
        assert!(self.write_byte(0xD0), "SLA+W ACK");
        assert!(self.write_byte(ptr), "указатель ACK");
        self.start(); // повторный START
        assert!(self.write_byte(0xD1), "SLA+R ACK");
        let mut out = Vec::with_capacity(len);
        for i in 0..len {
            out.push(self.read_byte(i + 1 < len));
        }
        self.stop();
        out
    }

    fn advance_cycles(&mut self, cycles: u64) {
        self.sim.cpu.cycles += cycles;
        self.sim.sync(&self.sch);
    }
}

#[test]
fn soft_i2c_set_and_read_time_with_rollover() {
    let mut r = Rig::new();
    // Шина в покое подтянута к питанию
    assert!(r.scl_level(), "SCL подтянут к 1");
    assert!(r.sda_level(), "SDA подтянут к 1");
    assert!(r.sim.ds1307[&r.rtc].halted, "новый DS1307 остановлен (CH=1)");

    // Записываем 23:59:59, день 5, 31.12.2026 (секунды с CH=0 запускают генератор)
    r.write_regs(0x00, &[0x59, 0x59, 0x23, 0x05, 0x31, 0x12, 0x26]);
    let dev = &r.sim.ds1307[&r.rtc];
    assert!(!dev.halted, "запись секунд без бита CH запускает часы");
    assert_eq!(dev.datetime_string(), "23:59:59 31.12.2026");
    assert_eq!(dev.day, 5);
    assert!(dev.writes >= 7);

    // Читаем обратно через повторный START (как это делает прошивка)
    let t = r.read_regs(0x00, 7);
    assert_eq!(t, vec![0x59, 0x59, 0x23, 0x05, 0x31, 0x12, 0x26]);

    // Проходит ровно 1 секунда симуляции → 00:00:00 01.01.2027, день недели 6
    r.advance_cycles(CLOCK as u64);
    let t = r.read_regs(0x00, 7);
    assert_eq!(t, vec![0x00, 0x00, 0x00, 0x06, 0x01, 0x01, 0x27]);
    let dev = &r.sim.ds1307[&r.rtc];
    assert_eq!(dev.datetime_string(), "00:00:00 01.01.2027");
    assert_eq!(dev.day, 6);
    assert!(dev.reads >= 14);
    assert_eq!(r.sim.short_count, 0, "{:?}", r.sim.warnings);
}

#[test]
fn soft_i2c_ram_pointer_wrap_and_nack() {
    let mut r = Rig::new();

    // Чужой адрес (0x69) — устройство не отвечает
    r.start();
    assert!(!r.write_byte(0xD2), "адрес 0x69 не принадлежит DS1307 — NACK");
    r.stop();
    // Шина освободилась
    assert!(r.scl_level() && r.sda_level());

    // ОЗУ: запись с указателя 0x10
    r.write_regs(0x10, &[0xDE, 0xAD, 0xBE, 0xEF]);
    assert_eq!(r.read_regs(0x10, 4), vec![0xDE, 0xAD, 0xBE, 0xEF]);
    // Указатель автоматически переходит с 0x3E на 0x3F, затем на 0x00 (регистр секунд)
    r.write_regs(0x3E, &[0x11, 0x22]);
    assert_eq!(r.read_regs(0x3E, 2), vec![0x11, 0x22]);
    assert_eq!(r.sim.ds1307[&r.rtc].ptr, 0x00, "после 0x3F указатель перешёл на 0x00");
    assert_eq!(r.sim.ds1307[&r.rtc].sec, 0x00, "два байта записались только в ОЗУ (0x3E, 0x3F)");
    assert_eq!(r.sim.ds1307[&r.rtc].ram[55], 0x22);
    assert_eq!(r.sim.ds1307[&r.rtc].ram[54], 0x11);
    // Третий байт с указателя 0x3E попадает в регистр секунд (0x00) — часы запускаются
    r.write_regs(0x3E, &[0x00, 0x00, 0x45]);
    assert_eq!(r.sim.ds1307[&r.rtc].sec, 45, "0x45 в BCD — это 45 секунд");
    assert!(!r.sim.ds1307[&r.rtc].halted);
    assert_eq!(r.sim.ds1307[&r.rtc].reg(0x00), 0x45);
    assert_eq!(r.sim.ds1307[&r.rtc].ram[54], 0x00);
    assert_eq!(r.sim.ds1307[&r.rtc].ram[55], 0x00);

    // Остановка часов битом CH и возобновление
    r.write_regs(0x00, &[0x80 | 0x30]);
    assert!(r.sim.ds1307[&r.rtc].halted);
    let before = r.sim.ds1307[&r.rtc].datetime_string();
    r.advance_cycles(3 * CLOCK as u64);
    assert_eq!(r.sim.ds1307[&r.rtc].datetime_string(), before, "CH=1 — часы стоят");
    // Чтение при остановленных часах: в регистре секунд виден бит CH=1 (0x80|0x30)
    let t = r.read_regs(0x00, 1);
    assert_eq!(t[0], 0xB0);
    // Снятие CH: записываем 0x30 — часы снова идут
    r.write_regs(0x00, &[0x30]);
    r.advance_cycles(CLOCK as u64);
    assert_eq!(r.sim.ds1307[&r.rtc].sec, 31);

    // Выход SQW/OUT: SQWE=1, RS=00 → меандр 1 Гц (низкий в первой половине периода)
    r.write_regs(0x07, &[0x10]);
    // Подводим время к началу секунды, чтобы фаза меандра была предсказуемой
    let rem = r.sim.cpu.cycles % CLOCK as u64;
    r.advance_cycles(CLOCK as u64 - rem);
    r.advance_cycles(CLOCK as u64 / 8); // фаза 0,125 — низкий уровень
    let p_low = r.sim.pin_signals(&r.sch).get(&(r.rtc, DS1307_SQW)).copied();
    r.advance_cycles(CLOCK as u64 / 2); // фаза 0,625 — высокий уровень (отпущено)
    let p_high = r.sim.pin_signals(&r.sch).get(&(r.rtc, DS1307_SQW)).copied();
    assert!(
        p_low.map_or(false, |s| s.low_drive && !s.level),
        "первая половина периода — низкий: {:?}",
        p_low
    );
    assert!(
        p_high.map_or(false, |s| s.level && !s.low_drive),
        "вторая половина — высокий: {:?}",
        p_high
    );
    assert_eq!(r.sim.short_count, 0, "{:?}", r.sim.warnings);
}
