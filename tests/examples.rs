//! Геометрия встроенных примеров: соединения проводов обозначены узлами (жирными точками),
//! пересечения без узла — просто пересечения без соединения; провода не накладываются
//! друг на друга и не проходят через чужие выводы и узлы.

use atsim::app::examples;
use atsim::schematic::*;

fn seg_hits_rect_interior(p: [f32; 2], q: [f32; 2], x: [f32; 2]) -> bool {
    // Лежит ли точка x на отрезке pq (с допуском 0.5)
    let cross = (q[0] - p[0]) * (x[1] - p[1]) - (q[1] - p[1]) * (x[0] - p[0]);
    if (q[0] - p[0]).abs() > 0.5 && (q[1] - p[1]).abs() > 0.5 {
        return false; // не ортогональный отрезок (в примерах не должно быть)
    }
    if cross.abs() > 0.5 * ((q[0] - p[0]).abs() + (q[1] - p[1]).abs()).max(1.0) {
        return false;
    }
    let eps = 0.5;
    x[0] >= p[0].min(q[0]) - eps
        && x[0] <= p[0].max(q[0]) + eps
        && x[1] >= p[1].min(q[1]) - eps
        && x[1] <= p[1].max(q[1]) + eps
}

fn check_example(idx: usize) -> Vec<String> {
    let s = examples::build_example(idx);
    let sch = &s.sch;
    let mut problems: Vec<String> = Vec::new();
    let polys: Vec<Vec<[f32; 2]>> = sch.wires.iter().map(|w| sch.wire_points(w)).collect();

    for (i, w) in sch.wires.iter().enumerate() {
        let pts = &polys[i];
        if pts.len() < 2 {
            problems.push(format!("w{}: пустая трасса", i));
            continue;
        }
        let Some(pa) = sch.endpoint_pos(&w.a) else {
            problems.push(format!("w{}: конец {:?} не существует", i, w.a));
            continue;
        };
        let Some(pb) = sch.endpoint_pos(&w.b) else {
            problems.push(format!("w{}: конец {:?} не существует", i, w.b));
            continue;
        };
        if (pts[0][0] - pa[0]).abs() > 0.01 || (pts[0][1] - pa[1]).abs() > 0.01 {
            problems.push(format!("w{}: начало трассы {:?} не в {:?}", i, pts[0], pa));
        }
        if (pts.last().unwrap()[0] - pb[0]).abs() > 0.01
            || (pts.last().unwrap()[1] - pb[1]).abs() > 0.01
        {
            problems.push(format!("w{}: конец трассы {:?} не в {:?}", i, pts.last().unwrap(), pb));
        }
        // Провод не должен проходить через чужой вывод
        for c in &sch.components {
            let lay = sch.layout(c);
            for (k, pg) in lay.pins.iter().enumerate() {
                let tip = [c.pos[0] + pg.x, c.pos[1] + pg.y];
                let pref = PinRef { comp: c.id, pin: k };
                if w.a == WireEnd::Pin(pref) || w.b == WireEnd::Pin(pref) {
                    continue;
                }
                for seg in pts.windows(2) {
                    if seg_hits_rect_interior(seg[0], seg[1], tip) {
                        problems.push(format!(
                            "w{} проходит через чужой вывод {}.{} {:?}",
                            i, c.label, lay.pins[k].name, tip
                        ));
                    }
                }
            }
        }
        // ...и через чужой узел
        for j in &sch.junctions {
            if w.a == WireEnd::Node(j.id) || w.b == WireEnd::Node(j.id) {
                continue;
            }
            for seg in pts.windows(2) {
                if seg_hits_rect_interior(seg[0], seg[1], j.pos) {
                    problems.push(format!("w{} проходит через чужой узел J{} {:?}", i, j.id, j.pos));
                }
            }
        }
    }

    // У каждого узла не меньше двух проводов, и все они действительно сходятся в узле.
    for j in &sch.junctions {
        let deg = sch.node_degree(j.id);
        if deg < 2 {
            problems.push(format!("J{} {:?}: степень {} (ожидается ≥ 2)", j.id, j.pos, deg));
        }
        for (i, w) in sch.wires.iter().enumerate() {
            if w.a == WireEnd::Node(j.id) || w.b == WireEnd::Node(j.id) {
                let pts = &polys[i];
                let at_start = (pts[0][0] - j.pos[0]).abs() < 0.01 && (pts[0][1] - j.pos[1]).abs() < 0.01;
                let at_end = (pts.last().unwrap()[0] - j.pos[0]).abs() < 0.01
                    && (pts.last().unwrap()[1] - j.pos[1]).abs() < 0.01;
                if !at_start && !at_end {
                    problems.push(format!("w{}: узел J{} не совпадает с концом провода", i, j.id));
                }
            }
        }
    }

    // Пары проводов: никаких наложений и Т-касаний без узла.
    for i in 0..sch.wires.len() {
        for j in (i + 1)..sch.wires.len() {
            let wi = &sch.wires[i];
            let wj = &sch.wires[j];
            for a in 0..polys[i].len() - 1 {
                for b in 0..polys[j].len() - 1 {
                    let (p, q) = (polys[i][a], polys[i][a + 1]);
                    let (r, s) = (polys[j][b], polys[j][b + 1]);
                    let ih = (p[1] - q[1]).abs() < 0.5;
                    let jh = (r[1] - s[1]).abs() < 0.5;
                    if ih && jh && (p[1] - r[1]).abs() < 0.5 {
                        let lo = p[0].min(q[0]).max(r[0].min(s[0]));
                        let hi = p[0].max(q[0]).min(r[0].max(s[0]));
                        if hi - lo > 0.5 {
                            problems.push(format!(
                                "наложение w{} и w{} по x {}..{} при y={}",
                                i, j, lo, hi, p[1]
                            ));
                        }
                    } else if !ih && !jh && (p[0] - r[0]).abs() < 0.5 {
                        let lo = p[1].min(q[1]).max(r[1].min(s[1]));
                        let hi = p[1].max(q[1]).min(r[1].max(s[1]));
                        if hi - lo > 0.5 {
                            problems.push(format!(
                                "наложение w{} и w{} по y {}..{} при x={}",
                                i, j, lo, hi, p[0]
                            ));
                        }
                    } else if ih != jh {
                        let (hp, hq, vp, vq) = if ih { (p, q, r, s) } else { (r, s, p, q) };
                        let vx = vp[0];
                        let hy = hp[1];
                        if vx >= hp[0].min(hq[0]) - 0.5
                            && vx <= hp[0].max(hq[0]) + 0.5
                            && hy >= vp[1].min(vq[1]) - 0.5
                            && hy <= vp[1].max(vq[1]) + 0.5
                        {
                            let x = [vx, hy];
                            let at_end_i = (x[0] - polys[i].first().unwrap()[0]).abs() < 0.5
                                && (x[1] - polys[i].first().unwrap()[1]).abs() < 0.5
                                || (x[0] - polys[i].last().unwrap()[0]).abs() < 0.5
                                    && (x[1] - polys[i].last().unwrap()[1]).abs() < 0.5;
                            let at_end_j = (x[0] - polys[j].first().unwrap()[0]).abs() < 0.5
                                && (x[1] - polys[j].first().unwrap()[1]).abs() < 0.5
                                || (x[0] - polys[j].last().unwrap()[0]).abs() < 0.5
                                    && (x[1] - polys[j].last().unwrap()[1]).abs() < 0.5;
                            if at_end_i || at_end_j {
                                let shared = wi.a == wj.a || wi.a == wj.b || wi.b == wj.a || wi.b == wj.b;
                                let shared_node = (matches!(wi.a, WireEnd::Node(_)) || matches!(wi.b, WireEnd::Node(_))) && shared;
                                let shared_pin = (matches!(wi.a, WireEnd::Pin(_)) || matches!(wi.b, WireEnd::Pin(_))) && shared;
                                if !(at_end_i && at_end_j && (shared_node || shared_pin)) {
                                    problems.push(format!(
                                        "Т-касание/торец w{} и w{} в {:?} без общего узла",
                                        i, j, x
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    problems
}

#[test]
fn examples_have_no_unmarked_wire_joins() {
    for idx in 0..examples::EXAMPLES.len() {
        let problems = check_example(idx);
        assert!(
            problems.is_empty(),
            "пример {} ({}):\n  {}",
            idx,
            examples::EXAMPLES[idx].0,
            problems.join("\n  ")
        );
    }
}

#[test]
fn examples_with_shared_nets_have_junction_dots() {
    // В примерах с общими цепями GND/VCC стыки проводов обозначены узлами.
    let dots = |idx: usize| examples::build_example(idx).sch.junctions.len();
    assert_eq!(dots(0), 0, "мигание: провода не соединяются друг с другом");
    assert_eq!(dots(1), 2, "кнопка и реле: два узла на шине GND");
    assert_eq!(dots(2), 4, "термометр: узел VCC и три узла на шине GND");
    assert_eq!(dots(3), 1, "часы: узел GND TM1637 на проводе катода LED");
    assert_eq!(dots(4), 0, "UART и мигание (ATtiny2313): провода не соединяются друг с другом");
    for idx in 0..examples::EXAMPLES.len() {
        let sch = examples::build_example(idx).sch;
        for j in &sch.junctions {
            assert!(sch.node_degree(j.id) >= 3, "пример {}: узел J{} степени {}", idx, j.id, sch.node_degree(j.id));
        }
    }
}
