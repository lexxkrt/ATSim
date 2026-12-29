//! Узлы соединения проводов: электрическая связь цепей через узлы и соединение
//! геометрически пересекающихся проводов.

use atsim::avr::Chip;
use atsim::schematic::*;
use atsim::sim::Sim;

/// LED, подключённый к PB0, горит через цепочку узлов к GND (без прямого провода к выводу).
#[test]
fn led_lights_through_chain_of_junctions() {
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
    let led = sch.add_component(CompKind::Led { color: [255, 0, 0] }, [300.0, 160.0]);
    // Анод — напрямую к PB0
    assert!(sch.add_wire(PinRef { comp: mcu, pin: 4 }, PinRef { comp: led, pin: 0 }));
    // Катод → узел 1 → узел 2 → GND
    let n1 = sch.add_junction_at([270.0, 260.0]);
    let n2 = sch.add_junction_at([240.0, 280.0]);
    assert!(sch
        .add_wire_between(WireEnd::Pin(PinRef { comp: led, pin: 1 }), WireEnd::Node(n1))
        .is_some());
    assert!(sch.add_wire_between(WireEnd::Node(n1), WireEnd::Node(n2)).is_some());
    assert!(sch
        .add_wire_between(WireEnd::Node(n2), WireEnd::Pin(PinRef { comp: mcu, pin: 3 }))
        .is_some());

    let mut sim = Sim::new(Chip::Attiny13, 1_200_000);
    // PB0 = выход, высокий уровень
    sim.cpu.data[0x37] = 0x01; // DDRB
    sim.cpu.data[0x38] = 0x01; // PORTB
    sim.sync(&sch);
    assert_eq!(sim.short_count, 0, "{:?}", sim.warnings);
    assert_eq!(
        sim.led_on.get(&led).copied(),
        Some(true),
        "светодиод горит через цепочку узлов"
    );
    let sig = sim.pin_signals(&sch);
    let k = sig.get(&(led, 1)).copied().unwrap();
    assert!(k.low_drive && !k.level, "катод соединён с GND через узлы: {:?}", k);
    // Цепь катода и GND МК — одна и та же (одинаковый уровень)
    let gnd = sig.get(&(mcu, 3)).copied().unwrap();
    assert_eq!(gnd.level, k.level);
    assert!(gnd.low_drive);
}

/// Два провода пересекаются геометрически, но не соединены.
/// Узел в точке пересечения соединяет цепи (PB0 и GND — короткое замыкание).
#[test]
fn junction_at_crossing_connects_two_wires() {
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
    // PB0 (вывод 5) → узел A; ручная трасса: (230,180) → (300,180) → (300,120)
    let na = sch.add_junction_at([300.0, 120.0]);
    assert!(sch
        .add_wire_between(WireEnd::Pin(PinRef { comp: mcu, pin: 4 }), WireEnd::Node(na))
        .is_some());
    sch.wires[0].route = vec![[230.0, 180.0], [300.0, 180.0], [300.0, 120.0]];
    // GND (вывод 4) → узел B; ручная трасса: (80,180) → (62,180) → (62,140) → (320,140)
    let nb = sch.add_junction_at([320.0, 140.0]);
    assert!(sch
        .add_wire_between(WireEnd::Pin(PinRef { comp: mcu, pin: 3 }), WireEnd::Node(nb))
        .is_some());
    sch.wires[1].route = vec![
        [80.0, 180.0],
        [62.0, 180.0],
        [62.0, 140.0],
        [320.0, 140.0],
    ];
    let w0 = sch.wire_points(&sch.wires[0]);
    let w1 = sch.wire_points(&sch.wires[1]);
    assert!(w0.contains(&[300.0, 180.0]) && w0.contains(&[300.0, 120.0]), "{:?}", w0);
    assert!(w1.contains(&[62.0, 140.0]) && w1.contains(&[320.0, 140.0]), "{:?}", w1);

    let mut sim = Sim::new(Chip::Attiny13, 1_200_000);
    sim.cpu.data[0x37] = 0x01; // DDRB: PB0 — выход
    sim.cpu.data[0x38] = 0x01; // PORTB: PB0 = 1, GND = 0
    sim.sync(&sch);
    assert_eq!(sim.short_count, 0, "без узла цепи не соединены: {:?}", sim.warnings);

    // Точка пересечения (300,140) лежит на обоих проводах
    let near = sch.wires_near_point([300.0, 140.0], 1.0);
    assert_eq!(near, vec![0, 1], "пересекаются два провода");
    // Узел в точке пересечения разрезает оба провода и соединяет их
    let nj = sch.create_junction(&near, [300.0, 140.0]);
    assert_eq!(sch.node_degree(nj), 4, "четыре половины сходятся в узле");
    assert_eq!(sch.wires.len(), 4);
    sim.sync(&sch);
    assert_eq!(sim.short_count, 1, "PB0 (1) и GND (0) замкнуты через узел: {:?}", sim.warnings);
    assert!(
        sim.warnings.iter().any(|w| w.contains("КЗ")),
        "есть предупреждение о КЗ: {:?}",
        sim.warnings
    );
    // Удаление узла с четырьмя проводами убирает все его провода и осиротевшие узлы A и B
    sch.remove_junction(nj);
    assert_eq!(sch.wires.len(), 0);
    assert!(sch.junctions.is_empty());
    sim.sync(&sch);
    assert_eq!(sim.short_count, 0);
}

/// Два провода, автоматически проложенные к одному выводу GND: второй не накладывается
/// на первый, а стыкуется с ним узлом (жирной точкой). Оба катода электрически на GND.
#[test]
fn auto_wires_to_shared_pin_meet_at_junction() {
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
    let led1 = sch.add_component(CompKind::Led { color: [255, 0, 0] }, [330.0, 180.0]);
    let led2 = sch.add_component(CompKind::Led { color: [0, 255, 0] }, [330.0, 60.0]);
    let gnd = WireEnd::Pin(PinRef { comp: mcu, pin: 3 });
    let k1 = WireEnd::Pin(PinRef { comp: led1, pin: 1 });
    let k2 = WireEnd::Pin(PinRef { comp: led2, pin: 1 });
    let w0 = sch.add_wire_auto(k1, gnd.clone()).expect("первый провод");
    assert!(sch.wires[w0].route.is_empty(), "первый провод — автотрасса");
    assert!(sch.junctions.is_empty(), "пока проводов к выводу один — узлов нет");

    // Предпросмотр второго провода показывает стык узлом, но схему не меняет.
    let pv = sch.preview_wire(&k2, &gnd, None);
    assert!(pv.end_node, "второй провод стыкуется с первым через узел");
    assert!(sch.junctions.is_empty());

    let w1 = sch.add_wire_auto(k2.clone(), gnd.clone()).expect("второй провод");
    assert_eq!(sch.junctions.len(), 1, "появился один узел на первом проводе");
    let j = &sch.junctions[0];
    assert_eq!(sch.node_degree(j.id), 3);
    assert_eq!(sch.wires[w1].b, WireEnd::Node(j.id));
    assert_ne!(j.pos, [80.0, 180.0], "стык не в выводе GND, а на существующем проводе");
    let p1 = sch.wire_points(&sch.wires[w1]);
    assert_eq!(*p1.last().unwrap(), j.pos);
    assert!(
        !p1.contains(&[80.0, 180.0]),
        "второй провод не доходит до вывода GND и не накладывается на первый: {:?}",
        p1
    );
    // Узел лежит на ломаной первого провода (первый провод разрезан в месте стыка).
    assert_eq!(*sch.wire_points(&sch.wires[w0]).last().unwrap(), j.pos);

    // Повторный провод между уже соединёнными концами не создаётся.
    let wires_before = sch.wires.len();
    assert!(sch.add_wire_auto(k2, gnd).is_none());
    assert_eq!(sch.wires.len(), wires_before);
    assert_eq!(sch.junctions.len(), 1);

    // Электрически оба катода сидят на GND через узел.
    let mut sim = Sim::new(Chip::Attiny13, 1_200_000);
    sim.sync(&sch);
    assert_eq!(sim.short_count, 0, "{:?}", sim.warnings);
    let sig = sim.pin_signals(&sch);
    for led in [led1, led2] {
        let k = sig.get(&(led, 1)).copied().unwrap();
        assert!(k.low_drive && !k.level, "катод {:?} на GND через узел: {:?}", led, k);
    }
}

/// Ответвление от провода: узел появляется только в месте стыка, а при удалении
/// ответвления узел исчезает и исходный провод восстанавливается с той же трассой.
#[test]
fn branch_wire_creates_junction_and_removal_restores_wire() {
    let mut sch = Schematic::default();
    let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
    let led = sch.add_component(CompKind::Led { color: [255, 0, 0] }, [330.0, 100.0]);
    assert!(sch.add_wire(PinRef { comp: mcu, pin: 4 }, PinRef { comp: led, pin: 0 }));
    assert!(sch.junctions.is_empty(), "до ответвления узлов нет");
    let before = sch.wire_points(&sch.wires[0]);
    assert!(before.len() >= 4, "автотрасса с изломами: {:?}", before);
    // Точка на среднем участке автотрассы
    let (a, b) = (before[1], before[2]);
    let q = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    let nid = sch.create_junction(&[0], q);
    assert_eq!(sch.junctions.len(), 1);
    // Присоединяем к узлу ответвление (катод светодиода → узел): степень узла 3
    let branch = sch
        .add_wire_between(
            WireEnd::Node(nid),
            WireEnd::Pin(PinRef { comp: led, pin: 1 }),
        )
        .unwrap();
    assert_eq!(sch.node_degree(nid), 3);
    assert_eq!(sch.wires.len(), 3);
    // Удаляем ответвление — узел с двумя оставшимися половинами сливается в исходный провод
    sch.remove_wire(branch);
    assert_eq!(sch.wires.len(), 1, "остался один провод");
    assert!(sch.junctions.is_empty(), "лишний узел убран");
    let after = sch.wire_points(&sch.wires[0]);
    assert_eq!(after, before, "геометрия провода сохранена");
    assert_eq!(sch.wires[0].a, WireEnd::Pin(PinRef { comp: mcu, pin: 4 }));
    assert_eq!(sch.wires[0].b, WireEnd::Pin(PinRef { comp: led, pin: 0 }));
    // Посторонний узел на проводе (степень 2) при удалении тоже сливает провод обратно
    let nid = sch.create_junction(&[0], q);
    assert_eq!(sch.node_degree(nid), 2);
    sch.remove_junction(nid);
    assert_eq!(sch.wires.len(), 1);
    assert!(sch.junctions.is_empty());
    assert_eq!(sch.wire_points(&sch.wires[0]), before);
}
