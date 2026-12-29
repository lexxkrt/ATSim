//! Интерактивное полотно схемы: панорама, масштаб, перемещение компонентов и узлов,
//! прокладка проводов с узлами-ответвлениями, перемещение проводов, нажатие кнопок
//! и живая индикация уровней.

use super::canvas_draw::{draw_component, key_at, signal_color, signal_text};
use super::theme::*;
use crate::schematic::*;
use crate::sim::{PinSignal, Sim};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CursorIcon, FontId, Key, Painter, Pos2, Rect, Rounding,
    Shape, Stroke, Ui,
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct View {
    pub origin: Pos2,
    pub pan: egui::Vec2,
    pub zoom: f32,
}

impl View {
    pub fn to_screen(&self, p: [f32; 2]) -> Pos2 {
        self.origin + self.pan + vec2(p[0] * self.zoom, p[1] * self.zoom)
    }
    pub fn to_world(&self, s: Pos2) -> [f32; 2] {
        let v = (s - self.origin - self.pan) / self.zoom;
        [v.x, v.y]
    }
    pub fn rect(&self, pos: [f32; 2], w: f32, h: f32) -> Rect {
        Rect::from_min_max(
            self.to_screen(pos),
            self.to_screen([pos[0] + w, pos[1] + h]),
        )
    }
}

pub struct DrawCtx<'a> {
    pub sch: &'a Schematic,
    pub sim: &'a Sim,
    pub signals: &'a HashMap<(u32, usize), PinSignal>,
    pub view: View,
    pub sel_comp: Option<u32>,
    pub pending_wire: Option<WireEnd>,
    pub hover_pin: Option<PinRef>,
}

#[derive(Clone, Debug)]
enum Drag {
    Pan {
        start_pos: Pos2,
        start_pan: egui::Vec2,
    },
    Comp {
        id: u32,
        grab: [f32; 2],
    },
    Pot {
        id: u32,
    },
    Node {
        id: u32,
        grab: [f32; 2],
        press_pos: Pos2,
        moved: bool,
    },
    WireSeg {
        wire: usize,
        seg: usize,
    },
}

#[derive(Clone, Debug)]
pub struct CanvasState {
    pub pan: egui::Vec2,
    pub zoom: f32,
    pub fit_pending: bool,
    fit_size: egui::Vec2,
    pub show_grid: bool,
    pub pending_wire: Option<WireEnd>,
    pub hover_pin: Option<PinRef>,
    pub hover_node: Option<u32>,
    /// Позиция нажатия, с которого начата прокладка провода (для рисования «протяжкой»).
    wire_press: Option<Pos2>,
    drag: Option<Drag>,
    pressed_button: Option<u32>,
    /// Нажатая клавиша на схеме: (id компонента, строка, столбец) — клавиатура или TM1650.
    pressed_key: Option<(u32, u8, u8)>,
    pub last_size: egui::Vec2,
}

impl Default for CanvasState {
    fn default() -> Self {
        CanvasState {
            pan: egui::Vec2::ZERO,
            zoom: 1.0,
            fit_pending: true,
            fit_size: egui::Vec2::ZERO,
            show_grid: true,
            pending_wire: None,
            hover_pin: None,
            hover_node: None,
            wire_press: None,
            drag: None,
            pressed_button: None,
            pressed_key: None,
            last_size: egui::vec2(800.0, 500.0),
        }
    }
}

impl CanvasState {
    pub fn request_fit(&mut self) {
        self.fit_pending = true;
    }
    /// Приблизительный центр видимой области в логических координатах.
    pub fn world_center(&self) -> [f32; 2] {
        let c = self.last_size * 0.5 - self.pan;
        let z = self.zoom.max(0.05);
        [c.x / z, c.y / z]
    }
    pub fn cancel_wire(&mut self) -> bool {
        self.wire_press = None;
        self.pending_wire.take().is_some()
    }
}

pub fn pin_title(sch: &Schematic, r: &PinRef) -> String {
    let Some(c) = sch.comp(r.comp) else {
        return "?".into();
    };
    let lay = sch.layout(c);
    let pn = lay
        .pins
        .get(r.pin)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| format!("#{}", r.pin + 1));
    format!("{}.{}", c.label, pn)
}

/// Название конца провода для сообщений и свойств.
pub fn end_title(sch: &Schematic, e: &WireEnd) -> String {
    match e {
        WireEnd::Pin(p) => pin_title(sch, p),
        WireEnd::Node(id) => format!("Узел {}", id),
    }
}

fn fit_view(sch: &Schematic, rect: Rect, st: &mut CanvasState) {
    if let Some(b) = sch.overall_bounds() {
        let w = (b[2] - b[0]).max(120.0) + 130.0;
        let h = (b[3] - b[1]).max(90.0) + 120.0;
        let z = ((rect.width() - 30.0) / w)
            .min((rect.height() - 30.0) / h)
            .clamp(0.42, 1.25);
        let cx = (b[0] + b[2]) * 0.5;
        let cy = (b[1] + b[3]) * 0.5;
        st.zoom = z;
        st.pan = rect.size() * 0.5 - vec2(cx, cy) * z;
    } else {
        st.zoom = 1.0;
        st.pan = rect.size() * 0.5;
    }
}

fn update_pot(sch: &mut Schematic, id: u32, world_x: f32) {
    let Some(c) = sch.comp(id) else { return };
    let lay = sch.layout(c);
    let x0 = c.pos[0] + 10.0;
    let x1 = c.pos[0] + lay.w - 10.0;
    let new_pos = ((world_x - x0) / (x1 - x0)).clamp(0.0, 1.0);
    let mut changed = false;
    if let Some(c) = sch.comp_mut(id) {
        if let CompKind::Pot { pos } = &mut c.kind {
            if (*pos - new_pos).abs() > 0.002 {
                *pos = new_pos;
                changed = true;
            }
        }
    }
    if changed {
        sch.touch();
    }
}

fn draw_grid(p: &Painter, rect: Rect, view: &View) {
    let step = GRID * view.zoom;
    if step < 6.0 {
        return;
    }
    let major = step * 5.0;
    let ox = rect.left() + view.pan.x;
    let oy = rect.top() + view.pan.y;

    // Мелкие точки сетки.
    let start_x = ox - ((ox - rect.left()) / step).floor() * step;
    let start_y = oy - ((oy - rect.top()) / step).floor() * step;
    let mut x = start_x;
    while x <= rect.right() + 0.1 {
        let mut y = start_y;
        while y <= rect.bottom() + 0.1 {
            if x >= rect.left() - 0.1 && y >= rect.top() - 0.1 {
                let major_here = ((x - ox) / major - ((x - ox) / major).round()).abs() < 0.02
                    && ((y - oy) / major - ((y - oy) / major).round()).abs() < 0.02;
                if major_here {
                    p.circle_filled(pos2(x, y), 1.5, c_grid_dot_major());
                } else {
                    p.circle_filled(pos2(x, y), 1.0, c_grid_dot());
                }
            }
            y += step;
        }
        x += step;
    }
}

/// Сигнальный цвет узла: ищем вывод в той же цепи (обход по проводам и узлам).
fn node_color(sch: &Schematic, signals: &HashMap<(u32, usize), PinSignal>, node_id: u32) -> Color32 {
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![node_id];
    while let Some(nid) = stack.pop() {
        if !seen.insert(nid) {
            continue;
        }
        for w in &sch.wires {
            let other = if w.a == WireEnd::Node(nid) {
                Some(&w.b)
            } else if w.b == WireEnd::Node(nid) {
                Some(&w.a)
            } else {
                None
            };
            if let Some(o) = other {
                match o {
                    WireEnd::Pin(p) => {
                        let sig = signals.get(&(p.comp, p.pin)).copied().unwrap_or_default();
                        return signal_color(sig);
                    }
                    WireEnd::Node(o2) => stack.push(*o2),
                }
            }
        }
    }
    signal_color(PinSignal::default())
}

/// Список проводов, которые будут подключены к узлу в точке q (сам провод и пересекающие его).
fn wires_for_junction(sch: &Schematic, base: usize, q: [f32; 2], tol: f32) -> Vec<usize> {
    let mut ws = sch.wires_near_point(q, tol);
    if !ws.contains(&base) {
        ws.push(base);
    }
    ws.sort_unstable();
    ws.dedup();
    ws
}

/// Сообщение о добавленном проводе (с учётом автоматических стыков-узлов).
fn auto_wire_status(sch: &Schematic, idx: usize, from: &WireEnd, to: &WireEnd) -> String {
    let Some(w) = sch.wires.get(idx) else {
        return "Провод добавлен".into();
    };
    let a = end_title(sch, &w.a);
    let b = end_title(sch, &w.b);
    let at_start = w.a != *from && matches!(w.a, WireEnd::Node(_));
    let at_end = w.b != *to && matches!(w.b, WireEnd::Node(_));
    match (at_start, at_end) {
        (true, true) => format!("Провод {} — {} (стыки с существующими проводами)", a, b),
        (true, false) => format!("Провод {} — {} (начат от существующего провода)", a, b),
        (false, true) => format!("Провод {} — {} (присоединён к существующему проводу)", a, b),
        (false, false) => format!("Провод: {} — {}", a, b),
    }
}

/// Попытаться завершить прокладываемый провод в мировой точке world: вывод или узел —
/// соединить с ним; провод — поставить в месте стыка узел и присоединиться.
/// Возвращает статус, если допустимая цель найдена; None — цели нет (пустое место или корпус).
fn finish_wire_on_target(
    sch: &mut Schematic,
    from: &WireEnd,
    world: [f32; 2],
    z: f32,
    pin_tol: f32,
    node_tol: f32,
    wire_tol: f32,
    sel_comp: &mut Option<u32>,
    sel_wire: &mut Option<usize>,
    sel_junction: &mut Option<u32>,
) -> Option<String> {
    let pin_hit = sch.hit_pin(world, pin_tol);
    let node_hit = if pin_hit.is_none() {
        sch.hit_node(world, node_tol)
    } else {
        None
    };
    if let Some(pin) = pin_hit {
        let to = WireEnd::Pin(pin);
        if to == *from {
            return Some("Прокладка провода отменена".into());
        }
        return Some(match sch.add_wire_auto(from.clone(), to.clone()) {
            Some(idx) => auto_wire_status(sch, idx, from, &to),
            None => "Такой провод уже есть".into(),
        });
    }
    if let Some(nid) = node_hit {
        let to = WireEnd::Node(nid);
        if to == *from {
            return Some("Прокладка провода отменена".into());
        }
        return Some(match sch.add_wire_auto(from.clone(), to.clone()) {
            Some(idx) => auto_wire_status(sch, idx, from, &to),
            None => "Такой провод уже есть".into(),
        });
    }
    if sch.comp_at(world).is_some() {
        return None;
    }
    let (wi, q) = sch.wire_closest_point(world, wire_tol)?;
    // Провод присоединяется к другому проводу: в месте стыка образуется узел.
    // Сначала пробуем на копии схемы, чтобы при неудаче (провод уже есть)
    // не оставить на существующем проводе лишний узел.
    let ws = wires_for_junction(sch, wi, q, 4.5 / z);
    let mut trial = sch.clone();
    let nid = trial.create_junction(&ws, q);
    match trial.add_wire_auto(from.clone(), WireEnd::Node(nid)) {
        Some(idx) => {
            // Провод может прийти не в сам созданный узел, а в узел стыка с другим проводом.
            let end_node = match trial.wires[idx].b {
                WireEnd::Node(n) => n,
                _ => nid,
            };
            // Если созданный по щелчку узел оказался не нужен (провод пришёл в соседний
            // узел), убираем его — две половины разрезанного провода снова объединяются.
            if end_node != nid
                && trial.junction(nid).is_some()
                && trial.node_degree(nid) == 2
            {
                trial.remove_junction(nid);
            }
            let deg = trial.node_degree(end_node);
            *sch = trial;
            *sel_junction = Some(end_node);
            *sel_comp = None;
            *sel_wire = None;
            Some(format!(
                "Провод {} присоединён к проводу — узел {} (проводов в узле: {})",
                end_title(sch, from),
                end_node,
                deg
            ))
        }
        None => Some("Такой провод уже есть".into()),
    }
}

pub fn show(
    ui: &mut Ui,
    sch: &mut Schematic,
    sim: &mut Sim,
    st: &mut CanvasState,
    sel_comp: &mut Option<u32>,
    sel_wire: &mut Option<usize>,
    sel_junction: &mut Option<u32>,
) -> Option<String> {
    let mut status: Option<String> = None;
    let size = ui.available_size();
    if size.x < 20.0 || size.y < 20.0 {
        return None;
    }
    let (rect, surface) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    st.last_size = rect.size();
    if st.fit_pending {
        // Панели eframe/egui «устаканивают» размеры за 1–2 кадра, поэтому вписываем схему,
        // пока размер области не перестанет меняться.
        fit_view(sch, rect, st);
        if (st.fit_size - rect.size()).length() < 0.5 {
            st.fit_pending = false;
        } else {
            st.fit_size = rect.size();
        }
    }

    let mut view = View {
        origin: rect.min,
        pan: st.pan,
        zoom: st.zoom,
    };

    let (hover_pos, press_origin, latest_pos, pressed, primary_down, scroll_y, zoom_delta, esc) =
        ui.input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.press_origin(),
                i.pointer.latest_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.smooth_scroll_delta.y,
                i.zoom_delta(),
                i.key_pressed(Key::Escape),
            )
        });

    // Указатель именно над полотном (а не над диалогом/всплывающим окном поверх него).
    let in_canvas = surface.contains_pointer();
    // Масштаб колесом мыши относительно указателя.
    if let Some(hp) = hover_pos {
        if in_canvas && rect.contains(hp) {
            let factor = zoom_delta * (scroll_y * 0.0016).exp();
            if (factor - 1.0).abs() > 0.0005 {
                let new_zoom = (st.zoom * factor).clamp(0.35, 2.5);
                let w = view.to_world(hp);
                st.zoom = new_zoom;
                st.pan = (hp - rect.min) - vec2(w[0], w[1]) * new_zoom;
                view = View {
                    origin: rect.min,
                    pan: st.pan,
                    zoom: st.zoom,
                };
            }
        }
    }

    if esc && !ui.ctx().wants_keyboard_input() && st.pending_wire.take().is_some() {
        st.wire_press = None;
        status = Some("Прокладка провода отменена".into());
    }

    let z = view.zoom;
    let pin_tol = 10.0 / z;
    let node_tol = 11.0 / z;
    let wire_tol = 8.0 / z;

    // ---------------- Нажатие кнопки мыши в пределах полотна ----------------
    if pressed && in_canvas {
        if let Some(pos) = press_origin.or(hover_pos) {
            if rect.contains(pos) {
                let world = view.to_world(pos);
                if let Some(from) = st.pending_wire.take() {
                    // Завершение прокладываемого провода.
                    st.wire_press = None;
                    if let Some(msg) = finish_wire_on_target(
                        sch,
                        &from,
                        world,
                        z,
                        pin_tol,
                        node_tol,
                        wire_tol,
                        sel_comp,
                        sel_wire,
                        sel_junction,
                    ) {
                        status = Some(msg);
                    } else if let Some(id) = sch.comp_at(world) {
                        // Клик по корпусу компонента (не по выводу) — отменяем прокладку и выделяем компонент.
                        *sel_comp = Some(id);
                        *sel_wire = None;
                        *sel_junction = None;
                        status = Some("Прокладка провода отменена".into());
                    } else {
                        // Клик по пустому месту — прокладка отменяется (узлы бывают только на проводах).
                        status = Some("Прокладка провода отменена".into());
                    }
                } else if let Some(pin) = sch.hit_pin(world, pin_tol) {
                    st.pending_wire = Some(WireEnd::Pin(pin));
                    st.wire_press = Some(pos);
                    *sel_comp = Some(pin.comp);
                    *sel_wire = None;
                    *sel_junction = None;
                    status = Some(format!(
                        "Провод от {}: выберите второй вывод, узел или существующий провод (Esc — отмена)",
                        pin_title(sch, &pin)
                    ));
                } else if let Some(nid) = sch.hit_node(world, node_tol) {
                    // Нажатие на узел: выделяем и готовим перетаскивание; щелчок без движения
                    // на отпускании начнёт от узла новый провод.
                    *sel_junction = Some(nid);
                    *sel_comp = None;
                    *sel_wire = None;
                    if let Some(j) = sch.junction(nid) {
                        st.drag = Some(Drag::Node {
                            id: nid,
                            grab: [world[0] - j.pos[0], world[1] - j.pos[1]],
                            press_pos: pos,
                            moved: false,
                        });
                    }
                } else if let Some(id) = sch.comp_at(world) {
                    *sel_comp = Some(id);
                    *sel_wire = None;
                    *sel_junction = None;
                    let is_btn = sch.comp(id).map_or(false, |c| sch.is_button(c));
                    let latching = sch.comp(id).map_or(false, |c| sch.is_latching_button(c));
                    let label = sch.comp(id).map(|c| c.label.clone()).unwrap_or_default();
                    let is_pot = matches!(
                        sch.comp(id).map(|c| &c.kind),
                        Some(CompKind::Pot { .. })
                    );
                    // Кнопки и клавиши срабатывают только во время выполнения (F5): на паузе
                    // их можно выделять и перетаскивать, как остальные компоненты.
                    let key_hit = if sim.running {
                        sch.comp(id)
                            .and_then(|c| key_at(sch, c, world).map(|k| (c.kind.clone(), k)))
                    } else {
                        None
                    };
                    if let Some((kind, (kr, kc))) = key_hit {
                        if matches!(kind, CompKind::Keyboard { .. }) {
                            sim.set_keyboard_key(sch, id, kr, kc, true);
                            st.pressed_key = Some((id, kr, kc));
                            status = Some(format!(
                                "{}: нажата клавиша R{}–C{}",
                                label,
                                kr + 1,
                                kc + 1
                            ));
                        } else {
                            sim.set_tm1650_key(id, kr, kc, true);
                            st.pressed_key = Some((id, kr, kc));
                            let code = 0x44 | ((kr & 7) << 3) | (kc & 3);
                            status = Some(format!(
                                "{}: нажата клавиша 0x{:02X} (KI{}, DIG{})",
                                label,
                                code,
                                kr + 1,
                                kc + 1
                            ));
                        }
                    } else if is_btn && sim.running {
                        sim.set_button(sch, id, true);
                        if !latching {
                            st.pressed_button = Some(id);
                        }
                        status = Some(format!(
                            "{}: {}",
                            label,
                            if latching {
                                "состояние фиксатора переключено"
                            } else {
                                "кнопка нажата"
                            }
                        ));
                    } else if is_pot {
                        update_pot(sch, id, world[0]);
                        st.drag = Some(Drag::Pot { id });
                    } else {
                        let p = sch.comp(id).map(|c| c.pos).unwrap_or([0.0, 0.0]);
                        st.drag = Some(Drag::Comp {
                            id,
                            grab: [world[0] - p[0], world[1] - p[1]],
                        });
                    }
                } else if let Some((wi, seg, _)) = sch.hit_wire_segment(world, wire_tol) {
                    // Провод: выделяем и начинаем перетаскивание сегмента.
                    *sel_wire = Some(wi);
                    *sel_comp = None;
                    *sel_junction = None;
                    st.drag = Some(Drag::WireSeg { wire: wi, seg });
                } else {
                    *sel_comp = None;
                    *sel_wire = None;
                    *sel_junction = None;
                    st.drag = Some(Drag::Pan {
                        start_pos: pos,
                        start_pan: st.pan,
                    });
                }
            }
        }
    }

    // ---------------- Перетаскивание ----------------
    if primary_down {
        if let (Some(pos), Some(drag)) = (latest_pos.or(hover_pos), st.drag.as_mut()) {
            match drag {
                Drag::Pan {
                    start_pos,
                    start_pan,
                } => {
                    let np = *start_pan + (pos - *start_pos);
                    st.pan = np;
                    view.pan = np;
                }
                Drag::Comp { id, grab } => {
                    let world = view.to_world(pos);
                    let target = Schematic::snap([world[0] - grab[0], world[1] - grab[1]]);
                    let id = *id;
                    let mut moved = false;
                    if let Some(c) = sch.comp_mut(id) {
                        if c.pos != target {
                            c.pos = target;
                            moved = true;
                        }
                    }
                    if moved {
                        sch.touch();
                    }
                }
                Drag::Pot { id } => {
                    let world = view.to_world(pos);
                    update_pot(sch, *id, world[0]);
                }
                Drag::Node {
                    id,
                    grab,
                    press_pos,
                    moved,
                } => {
                    if (*press_pos - pos).length() > 4.0 {
                        *moved = true;
                    }
                    if *moved {
                        let world = view.to_world(pos);
                        let target = Schematic::snap([world[0] - grab[0], world[1] - grab[1]]);
                        let id = *id;
                        let mut changed = false;
                        if let Some(j) = sch.junction_mut(id) {
                            if j.pos != target {
                                j.pos = target;
                                changed = true;
                            }
                        }
                        if changed {
                            sch.touch();
                            status = Some(format!(
                                "Узел {} перемещён в ({:.0}; {:.0})",
                                id, target[0], target[1]
                            ));
                        }
                    }
                }
                Drag::WireSeg { wire, seg } => {
                    let world = view.to_world(pos);
                    if let Some(new_seg) = sch.move_wire_segment(*wire, *seg, world) {
                        *seg = new_seg;
                        status = Some("Трасса провода изменена (шаг сетки 10)".into());
                    }
                }
            }
        }
    } else {
        // Кнопка мыши отпущена
        if let Some(id) = st.pressed_button.take() {
            sim.set_button(sch, id, false);
        }
        if let Some((id, kr, kc)) = st.pressed_key.take() {
            let is_kb = matches!(
                sch.comp(id).map(|c| &c.kind),
                Some(CompKind::Keyboard { .. })
            );
            if is_kb {
                sim.set_keyboard_key(sch, id, kr, kc, false);
            } else {
                sim.set_tm1650_key(id, kr, kc, false);
            }
        }
        if let Some(p0) = st.wire_press.take() {
            // Рисование «протяжкой»: мышь увели от вывода и отпустили кнопку.
            // Отпустили на цели — завершаем провод; на пустом месте — отменяем прокладку.
            if let (Some(from), Some(pp)) = (st.pending_wire.clone(), latest_pos.or(hover_pos)) {
                if (pp - p0).length() > 6.0 {
                    st.pending_wire = None;
                    status = Some(if rect.contains(pp) {
                        let world = view.to_world(pp);
                        finish_wire_on_target(
                            sch,
                            &from,
                            world,
                            z,
                            pin_tol,
                            node_tol,
                            wire_tol,
                            sel_comp,
                            sel_wire,
                            sel_junction,
                        )
                        .unwrap_or_else(|| "Прокладка провода отменена".into())
                    } else {
                        "Прокладка провода отменена".into()
                    });
                }
            }
        }
        if let Some(d) = st.drag.take() {
            if let Drag::Node { id, moved: false, .. } = d {
                // Щелчок по узлу без перетаскивания — начинаем от него провод.
                st.pending_wire = Some(WireEnd::Node(id));
                status = Some(format!(
                    "Провод от узла {}: выберите вывод, узел или существующий провод (Esc — отмена)",
                    id
                ));
            }
        }
    }

    // Синхронизируем модель с учётом правок этого кадра и получаем уровни выводов.
    sim.sync(sch);
    let signals = sim.pin_signals(sch);

    // ---------------- Наведение ----------------
    let hover_world = hover_pos
        .filter(|p| in_canvas && rect.contains(*p))
        .map(|p| view.to_world(p));
    let hover_on_canvas = hover_world.is_some() && st.drag.is_none();

    let hover_pin_v = if hover_on_canvas {
        hover_world.and_then(|w| sch.hit_pin(w, pin_tol))
    } else {
        None
    };
    let hover_node_v = if hover_on_canvas && hover_pin_v.is_none() {
        hover_world.and_then(|w| sch.hit_node(w, node_tol))
    } else {
        None
    };
    st.hover_pin = hover_pin_v;
    st.hover_node = hover_node_v;
    let hover_comp_v = if hover_on_canvas && hover_pin_v.is_none() && hover_node_v.is_none() {
        hover_world.and_then(|w| sch.comp_at(w))
    } else {
        None
    };
    // Ближайший сегмент провода (для курсора/подсветки), когда не идёт прокладка провода.
    let hover_wire_v: Option<(usize, usize)> = if hover_on_canvas
        && st.pending_wire.is_none()
        && hover_pin_v.is_none()
        && hover_node_v.is_none()
        && hover_comp_v.is_none()
    {
        hover_world.and_then(|w| {
            sch.hit_wire_segment(w, wire_tol)
                .map(|(wi, seg, _)| (wi, seg))
        })
    } else {
        None
    };
    // Точка подключения к существующему проводу во время прокладки.
    let attach_v: Option<(usize, [f32; 2])> = if hover_on_canvas
        && st.pending_wire.is_some()
        && hover_pin_v.is_none()
        && hover_node_v.is_none()
        && hover_comp_v.is_none()
    {
        hover_world.and_then(|w| sch.wire_closest_point(w, wire_tol))
    } else {
        None
    };

    // Курсор.
    if in_canvas || st.drag.is_some() {
        let icon = if st.drag.is_some() {
            CursorIcon::Grabbing
        } else if st.pending_wire.is_some() {
            CursorIcon::Crosshair
        } else if hover_pin_v.is_some() || hover_node_v.is_some() {
            CursorIcon::PointingHand
        } else if let Some(id) = hover_comp_v {
            let c = sch.comp(id);
            let interactive = c.map_or(false, |c| {
                matches!(c.kind, CompKind::Pot { .. })
                    || (sim.running
                        && (sch.is_button(c)
                            || (matches!(c.kind, CompKind::Keyboard { .. })
                                || matches!(c.kind, CompKind::Tm1650 { keyboard: true }))
                                && hover_world.map_or(false, |hw| key_at(sch, c, hw).is_some())))
            });
            if interactive {
                CursorIcon::PointingHand
            } else {
                CursorIcon::Grab
            }
        } else if hover_wire_v.is_some() {
            CursorIcon::Grab
        } else {
            CursorIcon::Default
        };
        ui.ctx().set_cursor_icon(icon);
    }

    // ---------------- Отрисовка ----------------
    let p = ui.painter_at(rect);
    p.rect_filled(rect, Rounding::same(0.0), c_canvas_bg());
    if st.show_grid {
        draw_grid(&p, rect, &view);
    }

    // Провода.
    for (i, w) in sch.wires.iter().enumerate() {
        let pts = sch.wire_points(w);
        if pts.len() < 2 {
            continue;
        }
        let spts: Vec<Pos2> = pts.iter().map(|q| view.to_screen(*q)).collect();
        let sig = w
            .a
            .pin()
            .and_then(|pr| signals.get(&(pr.comp, pr.pin)).copied())
            .or_else(|| {
                w.b.pin()
                    .and_then(|pr| signals.get(&(pr.comp, pr.pin)).copied())
            })
            .unwrap_or_default();
        let color = signal_color(sig);
        let width = if sig.conflict { 3.2 } else { 2.4 };
        let selected = *sel_wire == Some(i);
        let hovered = hover_wire_v.map_or(false, |(wi, _)| wi == i);
        let attaching = attach_v.map_or(false, |(wi, _)| wi == i);
        if selected {
            p.add(Shape::line(
                spts.clone(),
                Stroke::new(7.5, accent_alpha(62)),
            ));
        } else if hovered || attaching {
            p.add(Shape::line(
                spts.clone(),
                Stroke::new(7.0, accent_alpha(56)),
            ));
        }
        p.add(Shape::line(spts, Stroke::new(width, color)));
    }

    // Компоненты, выводы и подписи.
    let dctx = DrawCtx {
        sch,
        sim,
        signals: &signals,
        view,
        sel_comp: *sel_comp,
        pending_wire: st.pending_wire.clone(),
        hover_pin: st.hover_pin,
    };
    let metal = Color32::from_rgb(0x8D, 0x95, 0x9F);
    for c in &sch.components {
        let lay = sch.layout(c);
        let body = view.rect(c.pos, lay.w, lay.h);
        let is_mcu = matches!(c.kind, CompKind::Mcu { .. });

        let label = match &c.kind {
            CompKind::Custom { def } => format!("{} · {}", c.label, def),
            _ => c.label.clone(),
        };
        if z >= 0.42 {
            p.text(
                pos2(body.left(), body.top() - 6.0),
                Align2::LEFT_BOTTOM,
                label,
                bold_font((12.0 * z).clamp(9.0, 13.5)),
                c_text(),
            );
        }

        draw_component(&p, &dctx, c, &lay, body);

        let sw = (2.0 * z).clamp(1.2, 3.0);
        for (i, pg) in lay.pins.iter().enumerate() {
            let tip = view.to_screen([c.pos[0] + pg.x, c.pos[1] + pg.y]);
            let anchor = view.to_screen([
                c.pos[0] + pg.x - pg.dx * PIN_STUB,
                c.pos[1] + pg.y - pg.dy * PIN_STUB,
            ]);
            p.line_segment([anchor, tip], Stroke::new(sw, metal));
            if !is_mcu && z >= 0.50 && !pg.name.is_empty() {
                // Имя вывода — над выводом между корпусом и точкой подключения,
                // чтобы провода, отходящие от точки подключения, его не перекрывали.
                let fs = (9.5 * z).clamp(7.8, 11.0);
                p.text(
                    pos2((anchor.x + tip.x) * 0.5, tip.y - (7.5 * z).clamp(5.8, 9.0)),
                    Align2::CENTER_CENTER,
                    &pg.name,
                    FontId::proportional(fs),
                    c_text_dim(),
                );
            }
            let _ = i;
        }
    }

    // Контактные точки выводов с цветом уровня сигнала.
    for c in &sch.components {
        let lay = sch.layout(c);
        for (i, pg) in lay.pins.iter().enumerate() {
            let pref = PinRef {
                comp: c.id,
                pin: i,
            };
            let tip = view.to_screen([c.pos[0] + pg.x, c.pos[1] + pg.y]);
            let sig = signals.get(&(c.id, i)).copied().unwrap_or_default();
            let active = st.pending_wire == Some(WireEnd::Pin(pref));
            let hovered = st.hover_pin == Some(pref);
            let color = if active {
                c_accent()
            } else {
                signal_color(sig)
            };
            let rad = if hovered || active { 5.6 } else { 3.8 };
            if hovered || active {
                p.circle_filled(tip, rad + 5.0, accent_alpha(46));
            }
            p.circle_filled(tip, rad + 1.5, c_canvas_bg());
            p.circle_filled(tip, rad, color);
            p.circle_stroke(
                tip,
                rad,
                Stroke::new(
                    1.0,
                    if hovered || active {
                        c_accent()
                    } else {
                        Color32::from_rgb(0x6B, 0x72, 0x80)
                    },
                ),
            );
            if sig.conflict {
                p.circle_stroke(tip, rad + 3.0, Stroke::new(1.6, c_sig_conflict()));
            }
        }
    }

    // Узлы соединения проводов (стыки проводов) — жирные точки цвета сигнала.
    for j in &sch.junctions {
        let deg = sch.node_degree(j.id);
        let color = node_color(sch, &signals, j.id);
        let sp = view.to_screen(j.pos);
        let selected = *sel_junction == Some(j.id);
        let hovered =
            st.hover_node == Some(j.id) || st.pending_wire == Some(WireEnd::Node(j.id));
        let r = (if deg >= 2 { 5.0 } else { 3.2 }) * z.clamp(0.6, 1.35);
        if selected || hovered {
            p.circle_filled(sp, r + 6.0, accent_alpha(52));
            p.circle_stroke(sp, r + 4.5, Stroke::new(2.2, c_accent()));
        }
        p.circle_filled(sp, r + 1.5, c_canvas_bg());
        if deg >= 2 {
            p.circle_filled(sp, r, color);
        } else {
            // Узел без проводов (из старых проектов) — кольцо
            p.circle_stroke(sp, r, Stroke::new(1.8, color));
        }
    }

    // Предпросмотр прокладываемого провода.
    // Над допустимой целью (вывод, узел, провод) — сплошная будущая трасса к ней;
    // над пустым местом — пунктирная трасса, следующая за курсором (щелчок отменит прокладку).
    if let Some(from) = st.pending_wire.clone() {
        // (цель, временная позиция узла при стыке с проводом или курсором, допустимая цель?)
        let preview: Option<(WireEnd, Option<[f32; 2]>, bool)> =
            if let Some(pin) = hover_pin_v.filter(|p| from != WireEnd::Pin(*p)) {
                Some((WireEnd::Pin(pin), None, true))
            } else if let Some(nid) = hover_node_v.filter(|n| from != WireEnd::Node(*n)) {
                Some((WireEnd::Node(nid), None, true))
            } else if let Some((_, q)) = attach_v {
                Some((WireEnd::Node(0), Some(q), true))
            } else {
                hover_world.map(|hw| (WireEnd::Node(0), Some(Schematic::snap(hw)), false))
            };
        if let Some((to, temp, valid)) = preview {
            let pv = sch.preview_wire(&from, &to, temp);
            if pv.pts.len() >= 2 {
                let spts: Vec<Pos2> = pv.pts.iter().map(|q| view.to_screen(*q)).collect();
                if valid {
                    p.add(Shape::line(spts, Stroke::new(2.3, accent_alpha(215))));
                } else {
                    // Трасса следует за курсором: пунктир до привязки к сетке.
                    p.extend(Shape::dashed_line(
                        &spts,
                        Stroke::new(2.2, accent_alpha(190)),
                        7.0,
                        5.0,
                    ));
                }
                let r = 5.0 * z.clamp(0.6, 1.35);
                if pv.start_node {
                    // Начало — будущий узел на существующем проводе
                    let sp = view.to_screen(pv.pts[0]);
                    p.circle_filled(sp, r + 1.5, c_canvas_bg());
                    p.circle_filled(sp, r, c_accent());
                }
                let end = view.to_screen(*pv.pts.last().unwrap());
                if valid && pv.end_node {
                    // Точка будущего узла (стык с существующим проводом или готовый узел)
                    p.circle_filled(end, r + 1.5, c_canvas_bg());
                    p.circle_filled(end, r, c_accent());
                    p.circle_stroke(end, r + 4.5, Stroke::new(2.0, c_accent()));
                } else if valid {
                    p.circle_filled(end, 5.0, c_canvas_bg());
                    p.circle_stroke(end, 5.0, Stroke::new(2.2, c_accent()));
                } else {
                    // Курсор над пустым местом: открытое кольцо в точке привязки
                    p.circle_filled(end, 5.0, c_canvas_bg());
                    p.circle_stroke(end, 5.0, Stroke::new(1.8, accent_alpha(190)));
                }
            }
        }
    }

    // Плашка режима прокладки провода.
    if st.pending_wire.is_some() {
        let banner = Rect::from_min_size(
            pos2(rect.left() + 12.0, rect.top() + 12.0),
            vec2(470.0, 30.0),
        );
        p.rect(
            banner,
            Rounding::same(6.0),
            c_overlay_bg(),
            Stroke::new(1.0, c_accent()),
        );
        p.circle_filled(
            pos2(banner.left() + 14.0, banner.center().y),
            4.0,
            c_accent(),
        );
        p.text(
            pos2(banner.left() + 25.0, banner.center().y),
            Align2::LEFT_CENTER,
            "Провод: выберите вывод, узел или существующий провод · Esc — отмена",
            FontId::proportional(11.6),
            c_accent_dark(),
        );
    }

    // Пустая схема — подсказка.
    if sch.components.is_empty() && sch.wires.is_empty() && sch.junctions.is_empty() {
        let c = rect.center();
        let card = Rect::from_center_size(c, vec2(430.0, 92.0));
        p.rect(
            card,
            Rounding::same(10.0),
            c_overlay_bg(),
            Stroke::new(1.0, c_border()),
        );
        p.text(
            pos2(c.x, c.y - 20.0),
            Align2::CENTER_CENTER,
            "Схема пуста",
            bold_font(16.0),
            c_text(),
        );
        p.text(
            pos2(c.x, c.y + 6.0),
            Align2::CENTER_CENTER,
            "Добавьте микроконтроллер и модули из библиотеки слева,",
            FontId::proportional(12.2),
            c_text_dim(),
        );
        p.text(
            pos2(c.x, c.y + 24.0),
            Align2::CENTER_CENTER,
            "затем соедините выводы проводами и загрузите прошивку.",
            FontId::proportional(12.2),
            c_text_dim(),
        );
    }

    // Легенда уровней внизу справа.
    if rect.width() >= 560.0 && !sch.components.is_empty() {
        let items: [(&str, Color32); 5] = [
            ("высокий", c_sig_high()),
            ("низкий", c_sig_low()),
            ("подтяжка", c_sig_pullup()),
            ("обрыв", c_sig_float()),
            ("КЗ", c_sig_conflict()),
        ];
        let w = items
            .iter()
            .map(|(t, _)| 12.0 + 12.0 + t.chars().count() as f32 * 5.9 + 6.0)
            .sum::<f32>()
            + 8.0;
        let lr = Rect::from_min_size(
            pos2(rect.right() - 12.0 - w, rect.bottom() - 12.0 - 26.0),
            vec2(w, 26.0),
        );
        p.rect(
            lr,
            Rounding::same(6.0),
            c_overlay_soft(),
            Stroke::new(1.0, c_border()),
        );
        let mut x = lr.left() + 10.0;
        for (t, c) in items {
            p.circle_filled(pos2(x + 3.5, lr.center().y), 3.6, c);
            x += 13.0;
            p.text(
                pos2(x, lr.center().y),
                Align2::LEFT_CENTER,
                t,
                FontId::proportional(10.8),
                c_text_dim(),
            );
            x += t.chars().count() as f32 * 5.9 + 9.0;
        }
    }

    // Всплывающая подсказка по выводу.
    if st.pending_wire.is_none() {
        if let (Some(pref), Some(hp)) = (st.hover_pin, hover_pos) {
            if rect.contains(hp) {
                let title = pin_title(sch, &pref);
                let sig = signals.get(&(pref.comp, pref.pin)).copied().unwrap_or_default();
                let desc = signal_text(sig);
                let w = (title.chars().count() as f32 * 6.9)
                    .max(desc.chars().count() as f32 * 6.4)
                    + 22.0;
                let mut tl = hp + vec2(14.0, 16.0);
                tl.x = tl.x.min(rect.right() - w - 6.0);
                tl.y = tl.y.min(rect.bottom() - 46.0);
                let tr = Rect::from_min_size(tl, vec2(w, 42.0));
                p.rect(
                    tr,
                    Rounding::same(6.0),
                    c_overlay_bg(),
                    Stroke::new(1.0, c_border_strong()),
                );
                p.text(
                    pos2(tr.left() + 10.0, tr.top() + 13.0),
                    Align2::LEFT_CENTER,
                    title,
                    bold_font(11.8),
                    c_text(),
                );
                p.text(
                    pos2(tr.left() + 10.0, tr.top() + 29.0),
                    Align2::LEFT_CENTER,
                    desc,
                    FontId::proportional(10.8),
                    signal_color(sig),
                );
            }
        }
    }

    status
}
