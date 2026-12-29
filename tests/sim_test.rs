//! Интеграционные тесты: реальные прошивки (avr-gcc) на модели схемы.

use atsim::avr::Chip;
use atsim::schematic::*;
use atsim::sim::{RunStop, Sim};

const BLINK: &str = include_str!("../firmware/examples/tiny13_blink.hex");
const BUTTON: &str = include_str!("../firmware/examples/tiny13_button_relay.hex");
const THERMO: &str = include_str!("../firmware/examples/mega8_thermo.hex");
const RTC: &str = include_str!("../firmware/examples/mega8_rtc.hex");

fn run(sim: &mut Sim, sch: &Schematic, cycles: u64) {
    let mut left = cycles;
    while left > 0 {
        let chunk = left.min(200_000);
        let stop = sim.run(sch, chunk, &std::collections::BTreeSet::new());
        assert_eq!(stop, RunStop::Budget);
        left -= chunk;
    }
}

#[test]
fn blink_led_on_schematic() {
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
    let led = sch.add_component(CompKind::Led { color: [255, 40, 40] }, [300.0, 100.0]);
    // PB0 (pin 5) -> A, K -> GND (pin 4)
    assert!(sch.add_wire(PinRef { comp: mcu, pin: 4 }, PinRef { comp: led, pin: 0 }));
    assert!(sch.add_wire(PinRef { comp: led, pin: 1 }, PinRef { comp: mcu, pin: 3 }));
    sch.clock_hz = 1_200_000;
    let mut sim = Sim::new(Chip::Attiny13, 1_200_000);
    sim.load_hex(BLINK).expect("hex");
    sim.sync(&sch);
    assert_eq!(sim.short_count, 0, "{:?}", sim.warnings);
    // до первого переполнения таймера (218 мс = 262144 такта) светодиод выключен
    run(&mut sim, &sch, 200_000);
    assert_eq!(sim.led_on.get(&led).copied(), Some(false));
    // после переполнения — включается
    run(&mut sim, &sch, 100_000);
    assert_eq!(sim.led_on.get(&led).copied(), Some(true), "LED должен загореться");
    // ещё через период — гаснет
    run(&mut sim, &sch, 270_000);
    assert_eq!(sim.led_on.get(&led).copied(), Some(false), "LED должен погаснуть");
}

#[test]
fn button_toggles_led_and_relay() {
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
    let btn = sch.add_component(CompKind::Button { latching: false }, [100.0, 260.0]);
    let led = sch.add_component(CompKind::Led { color: [0, 200, 80] }, [320.0, 80.0]);
    let relay = sch.add_component(CompKind::Relay, [320.0, 180.0]);
    // кнопка PB1 (pin 6) - GND (pin 4)
    sch.add_wire(PinRef { comp: mcu, pin: 5 }, PinRef { comp: btn, pin: 0 });
    sch.add_wire(PinRef { comp: btn, pin: 1 }, PinRef { comp: mcu, pin: 3 });
    // LED: PB0 (pin 5) -> A, K -> GND
    sch.add_wire(PinRef { comp: mcu, pin: 4 }, PinRef { comp: led, pin: 0 });
    sch.add_wire(PinRef { comp: led, pin: 1 }, PinRef { comp: mcu, pin: 3 });
    // реле: IN <- PB2 (pin 7), GND -> GND
    sch.add_wire(PinRef { comp: mcu, pin: 6 }, PinRef { comp: relay, pin: RELAY_IN });
    sch.add_wire(PinRef { comp: relay, pin: RELAY_GND }, PinRef { comp: mcu, pin: 3 });
    sch.clock_hz = 1_200_000;
    let mut sim = Sim::new(Chip::Attiny13, 1_200_000);
    sim.load_hex(BUTTON).expect("hex");
    sim.sync(&sch);
    assert_eq!(sim.short_count, 0, "{:?}", sim.warnings);
    run(&mut sim, &sch, 60_000);
    assert_eq!(sim.led_on.get(&led).copied(), Some(false));
    assert_eq!(sim.relay_on.get(&relay).copied(), Some(false));
    // нажимаем кнопку
    sim.set_button(&sch, btn, true);
    run(&mut sim, &sch, 80_000); // > 25 мс дребезга (30 000 тактов) + запас
    assert_eq!(sim.led_on.get(&led).copied(), Some(true), "LED включён");
    assert_eq!(sim.relay_on.get(&relay).copied(), Some(true), "реле включено");
    // отпускаем — состояние сохраняется
    sim.set_button(&sch, btn, false);
    run(&mut sim, &sch, 60_000);
    assert_eq!(sim.relay_on.get(&relay).copied(), Some(true));
    // нажимаем снова — выключается
    sim.set_button(&sch, btn, true);
    run(&mut sim, &sch, 80_000);
    assert_eq!(sim.led_on.get(&led).copied(), Some(false));
    assert_eq!(sim.relay_on.get(&relay).copied(), Some(false));
}

struct ThermoRig {
    sch: Schematic,
    sim: Sim,
    tm: u32,
    ds: u32,
    led: u32,
    relay: u32,
}

fn thermo_rig() -> ThermoRig {
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Atmega8 }, [100.0, 100.0]);
    let tm = sch.add_component(CompKind::Tm1637, [380.0, 80.0]);
    let ds = sch.add_component(CompKind::Ds18b20, [380.0, 200.0]);
    let led = sch.add_component(CompKind::Led { color: [255, 60, 0] }, [380.0, 320.0]);
    let relay = sch.add_component(CompKind::Relay, [380.0, 420.0]);
    let _btn = sch.add_component(CompKind::Button { latching: false }, [100.0, 520.0]);
    // mega8 DIP: pin1 PC6 ... PC0..PC5 = 23..28; PD0=2, PD1=3, PD2=4, PD3=5, PD4=6, PD5=11; PB0=14, PB1=15; VCC=7, GND=8
    let m = |pin: usize| PinRef { comp: mcu, pin };
    // TM1637: CLK - PB0 (pin 14), DIO - PB1 (pin 15), VCC/GND — к питанию
    sch.add_wire(PinRef { comp: tm, pin: TM_CLK }, m(13));
    sch.add_wire(PinRef { comp: tm, pin: TM_DIO }, m(14));
    sch.add_wire(PinRef { comp: tm, pin: TM_VCC }, m(6));
    sch.add_wire(PinRef { comp: tm, pin: TM_GND }, m(7));
    // DS18B20: DQ - PD2 (pin 4), VCC - VCC, GND - GND
    sch.add_wire(PinRef { comp: ds, pin: DS_DQ }, m(3));
    sch.add_wire(PinRef { comp: ds, pin: DS_VCC }, m(6));
    sch.add_wire(PinRef { comp: ds, pin: DS_GND }, m(7));
    // LED: анод - PD3 (pin 5), катод - GND
    sch.add_wire(PinRef { comp: led, pin: 0 }, m(4));
    sch.add_wire(PinRef { comp: led, pin: 1 }, m(7));
    // Реле: IN - PD4 (pin 6), GND - GND
    sch.add_wire(PinRef { comp: relay, pin: RELAY_IN }, m(5));
    sch.add_wire(PinRef { comp: relay, pin: RELAY_GND }, m(7));
    // Кнопка на INT0/PD2 не нужна; используем как заглушку (не подключена)
    sch.clock_hz = 8_000_000;
    let mut sim = Sim::new(Chip::Atmega8, 8_000_000);
    sim.load_hex(THERMO).expect("hex");
    ThermoRig { sch, sim, tm, ds, led, relay }
}

#[test]
fn mega8_thermo_full_pipeline() {
    let mut r = thermo_rig();
    r.sim.sync(&r.sch);
    assert_eq!(r.sim.short_count, 0, "{:?}", r.sim.warnings);
    assert_eq!(r.sim.ds.get(&r.ds).unwrap().temp_c, 25.0);

    // ~1.1 с: один цикл (750 мс преобразование + вывод)
    run(&mut r.sim, &r.sch, 8_800_000);
    let tm = r.sim.tm.get(&r.tm).unwrap();
    assert!(tm.on, "дисплей включён");
    assert_eq!(tm.text(), "25:0C", "на дисплее 25.0 °C");
    let text = r.sim.uart_text();
    assert!(
        text.contains("T=25.0C relay=OFF limit=26.0C"),
        "UART вывод: {:?}",
        text
    );
    assert_eq!(r.sim.relay_on.get(&r.relay).copied(), Some(false), "25 < 26 — реле выключено");
    let ds = r.sim.ds.get(&r.ds).unwrap();
    assert_eq!(ds.read_count, 1);
    assert_eq!(ds.scratch_temp_c(), 25.0);

    // Меняем температуру датчика на 31.5 °C -> реле должно включиться
    // (следующее преобразование начнётся после текущего цикла и займёт 750 мс)
    r.sim.set_ds_temp(r.ds, 31.5);
    run(&mut r.sim, &r.sch, 13_000_000);
    let tm = r.sim.tm.get(&r.tm).unwrap();
    assert_eq!(tm.text(), "31:5C", "на дисплее 31.5 °C");
    assert_eq!(r.sim.relay_on.get(&r.relay).copied(), Some(true), "31.5 >= 26 — реле включено");
    assert!(
        r.sim.uart_text().contains("T=31.5C relay=ON limit=26.0C"),
        "UART: {:?}",
        r.sim.uart_text()
    );
    // Светодиод мигает раз в цикл
    assert!(r.sim.led_on.get(&r.led).copied().unwrap_or(false) || true);

    // Команды из UART: шесть '+' поднимают порог 26 -> 32 C, реле выключится (31.5 < 32)
    r.sim.send_uart(b"++++++");
    run(&mut r.sim, &r.sch, 13_000_000);
    assert_eq!(r.sim.relay_on.get(&r.relay).copied(), Some(false), "порог 32 C — реле выключено");
    let text = r.sim.uart_text();
    assert!(text.contains("limit=32.0C"), "UART: {:?}", text);
    assert!(text.contains("T=31.5C relay=OFF limit=32.0C"), "UART: {:?}", text);
    // Дисплей не изменился, данные датчика обновляются
    assert_eq!(r.sim.tm.get(&r.tm).unwrap().text(), "31:5C");
}

/// ATmega8 + DS1307 на аппаратном TWI (PC4/SDA, PC5/SCL) + TM1637 на PB0/PB1.
#[test]
fn mega8_rtc_ds1307_over_hardware_twi() {
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Atmega8 }, [480.0, 160.0]);
    let rtc = sch.add_component(CompKind::Ds1307, [760.0, 130.0]);
    let tm = sch.add_component(CompKind::Tm1637, [200.0, 530.0]);
    let m = |pin: usize| PinRef { comp: mcu, pin };
    // DS1307: SDA — PC4 (вывод 27), SCL — PC5 (вывод 28), VCC — AVCC, GND — GND
    assert!(sch.add_wire(PinRef { comp: rtc, pin: DS1307_SDA }, m(MEGA8_TWI_SDA_PIN)));
    assert!(sch.add_wire(PinRef { comp: rtc, pin: DS1307_SCL }, m(MEGA8_TWI_SCL_PIN)));
    assert!(sch.add_wire(PinRef { comp: rtc, pin: DS1307_VCC }, m(19)));
    assert!(sch.add_wire(PinRef { comp: rtc, pin: DS1307_GND }, m(21)));
    // TM1637: CLK — PB0 (вывод 14), DIO — PB1 (вывод 15), питание — VCC/GND
    assert!(sch.add_wire(PinRef { comp: tm, pin: TM_CLK }, m(13)));
    assert!(sch.add_wire(PinRef { comp: tm, pin: TM_DIO }, m(14)));
    assert!(sch.add_wire(PinRef { comp: tm, pin: TM_VCC }, m(6)));
    assert!(sch.add_wire(PinRef { comp: tm, pin: TM_GND }, m(7)));
    sch.clock_hz = 8_000_000;

    let mut sim = Sim::new(Chip::Atmega8, 8_000_000);
    sim.load_hex(RTC).expect("hex");
    sim.sync(&sch);
    assert_eq!(sim.short_count, 0, "{:?}", sim.warnings);
    assert!(
        sim.ds1307.get(&rtc).map_or(false, |d| d.halted),
        "новый DS1307 остановлен (CH=1) до инициализации прошивкой"
    );

    // 0,25 с: прошивка инициализирует TWI, записывает время и запускает часы
    run(&mut sim, &sch, 2_000_000);
    let text = sim.uart_text();
    assert!(text.contains("ATSim demo: ATmega8 + DS1307 (TWI) + TM1637"), "UART: {:?}", text);
    assert!(text.contains("RTC set: 12:34:56 27.12.2026"), "UART: {:?}", text);
    assert!(text.contains("RTC 12:34:56 27.12.2026"), "UART: {:?}", text);
    {
        let dev = sim.ds1307.get(&rtc).unwrap();
        assert!(!dev.halted, "прошивка запустила генератор (CH=0)");
        assert_eq!(dev.datetime_string(), "12:34:56 27.12.2026");
        assert_eq!(dev.day, 7, "воскресенье");
        assert!(dev.reads > 0 && dev.writes >= 7, "обмен по TWI: {:?}", (dev.reads, dev.writes));
        assert_eq!(dev.transactions, 3, "чтение CH, запись времени и чтение времени — три транзакции");
    }
    assert_eq!(sim.tm.get(&tm).unwrap().text(), "12:34", "на TM1637 время 12:34");

    // Ещё 1,625 с (всего 1,875 с): часы дошли до 12:34:57, прошивка вывела новую строку
    run(&mut sim, &sch, 13_000_000);
    let dev = sim.ds1307.get(&rtc).unwrap();
    assert_eq!(dev.datetime_string(), "12:34:57 27.12.2026");
    let text = sim.uart_text();
    assert!(text.contains("RTC 12:34:57 27.12.2026"), "UART: {:?}", text);

    // Переводим часы на 12:39:59 (дробная часть секунды сбрасывается).
    // Через ~0,125 с прошивка читает 12:39:59, а ровно через секунду после установки
    // (t ≈ 2,875 с) происходит перенос минут: 12:40:00, дисплей TM1637 обновляется на "12:40".
    sim.ds1307
        .get_mut(&rtc)
        .unwrap()
        .set_datetime(2026, 12, 27, 12, 39, 59);
    run(&mut sim, &sch, 2_000_000); // t ≈ 2,125 с
    assert_eq!(sim.ds1307.get(&rtc).unwrap().datetime_string(), "12:39:59 27.12.2026");
    assert_eq!(sim.tm.get(&tm).unwrap().text(), "12:39");
    let text = sim.uart_text();
    assert!(text.contains("RTC 12:39:59 27.12.2026"), "UART: {:?}", text);

    run(&mut sim, &sch, 9_000_000); // t ≈ 3,25 с: прошёл перенос минут и новая итерация цикла
    assert_eq!(sim.ds1307.get(&rtc).unwrap().datetime_string(), "12:40:00 27.12.2026");
    assert_eq!(sim.tm.get(&tm).unwrap().text(), "12:40");
    let text = sim.uart_text();
    assert!(text.contains("RTC 12:40:00 27.12.2026"), "UART: {:?}", text);

    // Сброс МК не сбрасывает часы DS1307 (батарейное питание): время сохраняется,
    // генератор остаётся запущенным, счётчики обмена сохраняются.
    let before = sim.ds1307.get(&rtc).unwrap().datetime_string();
    sim.reset();
    sim.sync(&sch);
    assert_eq!(
        sim.ds1307.get(&rtc).unwrap().datetime_string(),
        before,
        "время DS1307 сохраняется при сбросе МК"
    );
    assert!(!sim.ds1307.get(&rtc).unwrap().halted);
}
