//! Встроенные примеры: готовые схемы с прошивками, скомпилированными avr-gcc.

use super::session::Session;
use crate::avr::Chip;
use crate::schematic::*;

pub const EXAMPLES: [(&str, &str); 5] = [
    (
        "Мигание светодиодом — ATtiny13",
        "Прерывание по переполнению Timer0 переключает PB0; светодиод мигает с периодом около 0,44 с.",
    ),
    (
        "Кнопка и реле — ATtiny13",
        "Кнопка на PB1 с программным подавлением дребезга переключает светодиод на PB0 и реле на PB2.",
    ),
    (
        "Термометр с TM1637 и DS18B20 — ATmega8",
        "ATmega8 опрашивает DS18B20, выводит температуру на TM1637, управляет реле по порогу, шлёт отчёт в UART и принимает команды «+»/«−».",
    ),
    (
        "Часы на DS1307 — ATmega8",
        "ATmega8 читает DS1307 по аппаратному TWI (PC4/SDA, PC5/SCL), показывает часы и минуты на TM1637, печатает дату и время в UART; при CH=1 задаёт 12:34:56 27.12.2026.",
    ),
    (
        "UART 9600 и мигание — ATtiny2313",
        "ATtiny2313 раз в ~0,52 с переключает светодиод на PB0 (прерывание Timer0) и печатает строку в UART 9600; принятые байты возвращает эхом.",
    ),
];

pub fn build_example(idx: usize) -> Session {
    match idx {
        0 => example_blink(),
        1 => example_button_relay(),
        2 => example_thermo(),
        3 => example_rtc(),
        _ => example_t2313_uart(),
    }
}

fn pin(id: u32, p: usize) -> WireEnd {
    WireEnd::Pin(PinRef { comp: id, pin: p })
}

/// Автоматический провод между двумя выводами.
fn w(sch: &mut Schematic, a: (u32, usize), b: (u32, usize)) {
    let ok = sch.add_wire(PinRef { comp: a.0, pin: a.1 }, PinRef { comp: b.0, pin: b.1 });
    debug_assert!(ok, "пример: не удалось добавить провод {:?} — {:?}", a, b);
}

/// Провод между выводами/узлами с заданной вручную ортогональной трассой (включая концы).
fn wire(sch: &mut Schematic, a: WireEnd, b: WireEnd, route: &[[f32; 2]]) -> usize {
    let idx = sch
        .add_wire_between(a.clone(), b.clone())
        .unwrap_or_else(|| panic!("пример: не удалось добавить провод {:?} — {:?}", a, b));
    assert!(route.len() >= 2, "пример: пустая трасса провода");
    assert_eq!(
        route[0],
        sch.endpoint_pos(&a).unwrap(),
        "пример: начало трассы не совпадает с выводом"
    );
    assert_eq!(
        *route.last().unwrap(),
        sch.endpoint_pos(&b).unwrap(),
        "пример: конец трассы не совпадает с выводом"
    );
    sch.wires[idx].route = route.to_vec();
    sch.touch();
    idx
}

/// Присоединить вывод к существующему проводу в точке pos: в месте стыка образуется
/// узел (жирная точка), провод разрезается, а от узла к выводу идёт ветка с трассой route.
fn tap(sch: &mut Schematic, pos: [f32; 2], p: (u32, usize), route: &[[f32; 2]]) {
    let node = match sch.hit_node(pos, 0.5) {
        Some(n) => n,
        None => {
            let ws = sch.wires_near_point(pos, 0.5);
            assert!(!ws.is_empty(), "пример: нет провода для узла в {:?}", pos);
            sch.create_junction(&ws, pos)
        }
    };
    wire(sch, pin(p.0, p.1), WireEnd::Node(node), route);
}

fn example_blink() -> Session {
    let hex = include_str!("../../firmware/examples/tiny13_blink.hex");
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [140.0, 120.0]);
    let led = sch.add_component(CompKind::Led { color: [230, 70, 50] }, [370.0, 180.0]);
    // PB0 (вывод 5) → анод LED; катод → GND (вывод 4). Провода нигде не соединяются друг с другом.
    w(&mut sch, (mcu, 4), (led, 0));
    w(&mut sch, (led, 1), (mcu, 3));
    sch.clock_hz = 1_200_000;
    Session::from_schematic(
        "Мигание LED (ATtiny13)",
        sch,
        "tiny13_blink.hex",
        hex,
        "Пример «Мигание светодиодом»: нажмите «Запуск» (F5) — светодиод HL1 начнёт мигать.",
    )
}

fn example_button_relay() -> Session {
    let hex = include_str!("../../firmware/examples/tiny13_button_relay.hex");
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [240.0, 140.0]);
    let led = sch.add_component(CompKind::Led { color: [40, 180, 90] }, [470.0, 150.0]);
    let btn = sch.add_component(CompKind::Button { latching: false }, [470.0, 260.0]);
    let relay = sch.add_component(CompKind::Relay, [470.0, 380.0]);
    // Сигнальные цепи: PB1 → кнопка «1», PB0 → анод LED, PB2 → IN реле.
    w(&mut sch, (mcu, 5), (btn, 0));
    w(&mut sch, (mcu, 4), (led, 0));
    w(&mut sch, (mcu, 6), (relay, RELAY_IN));
    // Цепь GND: шина от катода HL1 к GND реле; кнопка и GND микроконтроллера
    // присоединяются к ней через узлы (жирные точки).
    wire(
        &mut sch,
        pin(led, 1),
        pin(relay, RELAY_GND),
        &[
            [540.0, 170.0], // HL1.K
            [574.0, 170.0],
            [574.0, 100.0],
            [180.0, 100.0],
            [180.0, 440.0],
            [450.0, 440.0], // K1.GND
        ],
    );
    // Кнопка «2» → узел на шине GND (внизу слева)
    tap(
        &mut sch,
        [180.0, 440.0],
        (btn, 1),
        &[
            [560.0, 280.0],
            [615.0, 280.0],
            [615.0, 490.0],
            [180.0, 490.0],
            [180.0, 440.0],
        ],
    );
    // GND МК → узел на шине GND (слева от МК)
    tap(&mut sch, [180.0, 220.0], (mcu, 3), &[[220.0, 220.0], [180.0, 220.0]]);
    sch.clock_hz = 1_200_000;
    Session::from_schematic(
        "Кнопка и реле (ATtiny13)",
        sch,
        "tiny13_button_relay.hex",
        hex,
        "Пример «Кнопка и реле»: запустите (F5) и нажимайте кнопку SB1 на схеме — переключатся светодиод HL1 и реле K1.",
    )
}

fn example_thermo() -> Session {
    let hex = include_str!("../../firmware/examples/mega8_thermo.hex");
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Atmega8 }, [480.0, 160.0]);
    let tm = sch.add_component(CompKind::Tm1637, [140.0, 530.0]);
    let ds = sch.add_component(CompKind::Ds18b20, [150.0, 120.0]);
    let led = sch.add_component(CompKind::Led { color: [255, 110, 20] }, [170.0, 470.0]);
    let relay = sch.add_component(CompKind::Relay, [190.0, 350.0]);
    // ATmega8 DIP: PC6=0 … PD0=1, PD1=2, PD2=3, PD3=4, PD4=5, VCC=6, GND=7 … PB0=13, PB1=14
    // Сигнальные цепи: TM1637 CLK/DIO — PB0/PB1, DS18B20 DQ — PD2,
    // анод LED — PD3, IN реле — PD4.
    w(&mut sch, (tm, TM_CLK), (mcu, 13));
    w(&mut sch, (tm, TM_DIO), (mcu, 14));
    w(&mut sch, (ds, DS_DQ), (mcu, 3));
    w(&mut sch, (led, 0), (mcu, 4));
    w(&mut sch, (relay, RELAY_IN), (mcu, 5));
    // Цепь VCC: общий провод от DS18B20.VCC к TM1637.VCC; к изгибу через узел подключён VCC МК.
    wire(
        &mut sch,
        pin(ds, DS_VCC),
        pin(tm, TM_VCC),
        &[
            [130.0, 160.0], // BK1.VCC
            [100.0, 160.0],
            [100.0, 300.0],
            [378.0, 300.0],
            [378.0, 550.0],
            [280.0, 550.0], // HG1.VCC
        ],
    );
    tap(&mut sch, [378.0, 300.0], (mcu, 6), &[[460.0, 300.0], [378.0, 300.0]]);
    // Цепь GND: шина от DS18B20.GND к GND МК (вывод 7); к ней через узлы подключены
    // GND реле, катод LED и GND TM1637.
    wire(
        &mut sch,
        pin(ds, DS_GND),
        pin(mcu, 7),
        &[
            [130.0, 180.0], // BK1.GND
            [93.0, 180.0],
            [93.0, 320.0],
            [460.0, 320.0], // DD1.GND
        ],
    );
    tap(
        &mut sch,
        [140.0, 320.0],
        (relay, RELAY_GND),
        &[[170.0, 410.0], [140.0, 410.0], [140.0, 320.0]],
    );
    tap(
        &mut sch,
        [326.0, 320.0],
        (led, 1),
        &[[240.0, 490.0], [326.0, 490.0], [326.0, 320.0]],
    );
    tap(
        &mut sch,
        [350.0, 320.0],
        (tm, TM_GND),
        &[[280.0, 570.0], [350.0, 570.0], [350.0, 320.0]],
    );
    sch.clock_hz = 8_000_000;
    Session::from_schematic(
        "Термометр (ATmega8)",
        sch,
        "mega8_thermo.hex",
        hex,
        "Пример «Термометр»: запустите (F5). Через ~1 с на TM1637 появится 25:0C, в консоли UART — отчёт. Меняйте температуру DS18B20 справа и отправляйте «++++++» в UART.",
    )
}

fn example_rtc() -> Session {
    let hex = include_str!("../../firmware/examples/mega8_rtc.hex");
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Atmega8 }, [480.0, 160.0]);
    let rtc = sch.add_component(CompKind::Ds1307, [760.0, 130.0]);
    let led = sch.add_component(CompKind::Led { color: [40, 180, 90] }, [150.0, 130.0]);
    let tm = sch.add_component(CompKind::Tm1637, [200.0, 530.0]);
    // DS1307 на аппаратном TWI ATmega8: SDA — PC4 (вывод 27), SCL — PC5 (вывод 28).
    w(&mut sch, (rtc, DS1307_SDA), (mcu, MEGA8_TWI_SDA_PIN));
    w(&mut sch, (rtc, DS1307_SCL), (mcu, MEGA8_TWI_SCL_PIN));
    // Питание DS1307: VCC — AVCC (вывод 20), GND — GND (вывод 22).
    wire(
        &mut sch,
        pin(rtc, DS1307_VCC),
        pin(mcu, 19),
        &[[890.0, 150.0], [927.0, 150.0], [927.0, 340.0], [630.0, 340.0]],
    );
    wire(
        &mut sch,
        pin(rtc, DS1307_GND),
        pin(mcu, 21),
        &[[890.0, 170.0], [950.0, 170.0], [950.0, 300.0], [630.0, 300.0]],
    );
    // Светодиод: анод — PD3 (вывод 5), катод — GND (вывод 7).
    w(&mut sch, (led, 0), (mcu, 4));
    w(&mut sch, (led, 1), (mcu, 7));
    // TM1637: CLK — PB0 (вывод 14), DIO — PB1 (вывод 15), питание — VCC (вывод 7).
    w(&mut sch, (tm, TM_CLK), (mcu, 13));
    w(&mut sch, (tm, TM_DIO), (mcu, 14));
    w(&mut sch, (tm, TM_VCC), (mcu, 6));
    // GND TM1637 присоединяется к проводу катода LED (цепь GND МК): в месте стыка — узел.
    tap(
        &mut sch,
        [430.0, 320.0],
        (tm, TM_GND),
        &[[340.0, 570.0], [430.0, 570.0], [430.0, 320.0]],
    );
    sch.clock_hz = 8_000_000;
    Session::from_schematic(
        "Часы DS1307 (ATmega8)",
        sch,
        "mega8_rtc.hex",
        hex,
        "Пример «Часы на DS1307»: нажмите «Запуск» (F5). Прошивка запустит часы DS1307 (12:34:56 27.12.2026), выведет время на TM1637 и в UART. Время и дату DS1307 можно менять в панели свойств справа.",
    )
}

fn example_t2313_uart() -> Session {
    let hex = include_str!("../../firmware/examples/tiny2313_uart.hex");
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny2313 }, [140.0, 120.0]);
    let led = sch.add_component(CompKind::Led { color: [230, 70, 50] }, [370.0, 200.0]);
    // PB0 (вывод 12, индекс 11) → анод LED; катод → GND (вывод 10, индекс 9).
    w(&mut sch, (mcu, 11), (led, 0));
    w(&mut sch, (led, 1), (mcu, 9));
    sch.clock_hz = 8_000_000;
    Session::from_schematic(
        "UART и мигание (ATtiny2313)",
        sch,
        "tiny2313_uart.hex",
        hex,
        "Пример «UART и мигание»: нажмите «Запуск» (F5) — светодиод HL1 мигает, в консоли UART появляются строки, а принятые байты возвращаются эхом.",
    )
}
