//! Движок симуляции схемы: электрическая модель, нетлист, виртуальные модули и UART.

use crate::avr::cpu::{Cpu, PinDrive};
use crate::avr::Chip;
use crate::devices::ds1307::DS1307_ADDR;
use crate::devices::{Ds1307, Ds18b20, Tm1637, Tm1650};
use crate::schematic::*;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Состояние аппаратного TWI-мастера ATmega8 (обмен на уровне транзакций).
#[derive(Clone, Copy, PartialEq, Eq)]
enum TwiPhase {
    Idle,
    /// После START: ожидается байт SLA+R/W из TWDR.
    Addr,
    /// Адресован мастер-передатчик: байты из TWDR пишутся в DS1307.
    Mtx,
    /// Адресован мастер-приёмник: по команде читается очередной байт DS1307.
    Mrx,
    /// Адрес не подтверждён (NACK) или приём завершён: ждём STOP/повторный START.
    Done,
}

pub const MAX_SPEED: f32 = 8.0;

/// Текстовая расшифровка сегментов 4-разрядного индикатора (для панели данных).
pub fn segs_text(segs: [u8; 4]) -> String {
    let mut s = String::new();
    for seg in segs {
        s.push(crate::devices::tm1637::seg_to_char(seg & 0x7F));
        if seg & 0x80 != 0 {
            s.push('.');
        }
    }
    s.trim_end_matches([' ', '.']).to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStop {
    /// Израсходован бюджет тактов.
    Budget,
    /// Остановка на точке останова.
    Breakpoint,
}

/// Уровень и характер сигнала на выводе (для отрисовки схемы и диагностики).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PinSignal {
    /// Логический уровень цепи (с учётом подтяжек).
    pub level: bool,
    /// Кто-то сильно тянет к питанию.
    pub high_drive: bool,
    /// Кто-то сильно тянет к земле.
    pub low_drive: bool,
    /// Линия удерживается только слабой подтяжкой к питанию.
    pub pull_up: bool,
    /// Конфликт уровней (сильный высокий и сильный низкий одновременно).
    pub conflict: bool,
}

/// Скомпилированный нетлист: каждой паре (компонент, вывод) соответствует номер цепи.
pub struct Netlist {
    net_of_pin: HashMap<(u32, usize), usize>,
    pub num_nets: usize,
    /// Список выводов каждой цепи (для диагностики).
    pub pins_in_net: Vec<Vec<(u32, usize)>>,
}

impl Netlist {
    pub fn net(&self, comp: u32, pin: usize) -> Option<usize> {
        self.net_of_pin.get(&(comp, pin)).copied()
    }
}

#[derive(Clone, Copy, Default)]
struct NetStat {
    hi: u32,
    lo: u32,
    weak_hi: u32,
}

impl NetStat {
    #[inline]
    fn level(&self) -> bool {
        if self.hi > 0 && self.lo > 0 {
            false
        } else if self.hi > 0 {
            true
        } else if self.lo > 0 {
            false
        } else {
            self.weak_hi > 0
        }
    }
    #[inline]
    fn conflict(&self) -> bool {
        self.hi > 0 && self.lo > 0
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Contrib {
    None,
    High,
    Low,
    PullUp,
}

fn add_contrib(st: &mut [NetStat], net: Option<usize>, c: Contrib) {
    if c == Contrib::None {
        return;
    }
    if let Some(n) = net {
        if let Some(s) = st.get_mut(n) {
            match c {
                Contrib::High => s.hi += 1,
                Contrib::Low => s.lo += 1,
                Contrib::PullUp => s.weak_hi += 1,
                Contrib::None => {}
            }
        }
    }
}

/// Уровень цепи без учёта (при exclude_low) собственного открытого выхода модуля.
fn ext_level(stats: &[NetStat], net: Option<usize>, exclude_low: bool) -> bool {
    let Some(n) = net else {
        return false;
    };
    let Some(s) = stats.get(n) else {
        return false;
    };
    let lo = s.lo.saturating_sub(exclude_low as u32);
    if s.hi > 0 && lo > 0 {
        false
    } else if s.hi > 0 {
        true
    } else if lo > 0 {
        false
    } else {
        s.weak_hi > 0
    }
}

fn build_netlist(
    sch: &Schematic,
    pressed: &HashSet<u32>,
    latched: &HashSet<u32>,
    relay_on: &HashMap<u32, bool>,
    kb_pressed: &HashSet<(u32, u8, u8)>,
) -> Netlist {
    let mut index: HashMap<(u32, usize), usize> = HashMap::new();
    let mut parent: Vec<usize> = Vec::new();
    for c in &sch.components {
        let n = sch.pin_count(&c.kind);
        for p in 0..n {
            let id = parent.len();
            index.insert((c.id, p), id);
            parent.push(id);
        }
    }
    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    fn union(parent: &mut [usize], a: usize, b: usize) {
        let ra = find(parent, a);
        let rb = find(parent, b);
        if ra != rb {
            parent[rb] = ra;
        }
    }
    // Узлы соединения проводов: каждый узел — отдельная вершина union-find.
    let mut node_idx: HashMap<u32, usize> = HashMap::new();
    for j in &sch.junctions {
        let id = parent.len();
        parent.push(id);
        node_idx.insert(j.id, id);
    }
    let end_idx = |e: &WireEnd| -> Option<usize> {
        match e {
            WireEnd::Pin(p) => index.get(&(p.comp, p.pin)).copied(),
            WireEnd::Node(id) => node_idx.get(id).copied(),
        }
    };
    for w in &sch.wires {
        if let (Some(a), Some(b)) = (end_idx(&w.a), end_idx(&w.b)) {
            union(&mut parent, a, b);
        }
    }
    for c in &sch.components {
        let conducting = pressed.contains(&c.id) || latched.contains(&c.id);
        if sch.is_button(c) && conducting {
            if let (Some(&a), Some(&b)) = (index.get(&(c.id, 0)), index.get(&(c.id, 1))) {
                union(&mut parent, a, b);
            }
        }
        if sch.is_relay(c) {
            let on = relay_on.get(&c.id).copied().unwrap_or(false);
            let (ca, cb) = if on {
                (RELAY_COM, RELAY_NO)
            } else {
                (RELAY_COM, RELAY_NC)
            };
            if let (Some(&a), Some(&b)) = (index.get(&(c.id, ca)), index.get(&(c.id, cb))) {
                union(&mut parent, a, b);
            }
        }
        // Матричная клавиатура: нажатая клавиша замыкает свой вывод строки и столбца.
        if let CompKind::Keyboard { rows, cols } = &c.kind {
            let rows_n = (*rows).clamp(1, KB_ROWS_MAX) as usize;
            let cols_n = (*cols).clamp(1, KB_COLS_MAX) as usize;
            for &(cid, r, col) in kb_pressed {
                if cid != c.id || (r as usize) >= rows_n || (col as usize) >= cols_n {
                    continue;
                }
                if let (Some(&a), Some(&b)) = (
                    index.get(&(c.id, r as usize)),
                    index.get(&(c.id, rows_n + col as usize)),
                ) {
                    union(&mut parent, a, b);
                }
            }
        }
    }
    let mut remap: HashMap<usize, usize> = HashMap::new();
    let mut net_of_pin = HashMap::with_capacity(index.len());
    let mut pins_in_net: Vec<Vec<(u32, usize)>> = Vec::new();
    for (&key, &node) in &index {
        let r = find(&mut parent, node);
        let net = match remap.get(&r) {
            Some(&n) => n,
            None => {
                let n = pins_in_net.len();
                remap.insert(r, n);
                pins_in_net.push(Vec::new());
                n
            }
        };
        net_of_pin.insert(key, net);
        pins_in_net[net].push(key);
    }
    let num_nets = pins_in_net.len();
    Netlist {
        net_of_pin,
        num_nets,
        pins_in_net,
    }
}

/// Состояние симуляции: процессор, виртуальные модули, электрическая модель.
pub struct Sim {
    pub chip: Chip,
    pub cpu: Cpu,
    pub clock_hz: u32,
    pub running: bool,
    /// Множитель скорости реального времени.
    pub speed: f32,
    /// Экземпляры датчиков DS18B20 по id компонента.
    pub ds: HashMap<u32, Ds18b20>,
    /// Экземпляры индикаторов TM1637 по id компонента.
    pub tm: HashMap<u32, Tm1637>,
    /// Экземпляры TM1650 (индикатор 4×8 с точками + клавиатура 4×7) по id компонента.
    pub tm1650: HashMap<u32, Tm1650>,
    /// Экземпляры часов реального времени DS1307 по id компонента.
    pub ds1307: HashMap<u32, Ds1307>,
    /// Горящие сегменты индикаторов (прямых 7-сегментных и TM1650): [DIG1..DIG4],
    /// бит 0 — A, … бит 6 — G, бит 7 — десятичная точка.
    pub seg_display: HashMap<u32, [u8; 4]>,
    /// Нажатые клавиши матричных клавиатур: (id компонента, строка, столбец).
    pub kb_pressed: HashSet<(u32, u8, u8)>,
    /// Нажатые (удерживаемые) кнопки.
    pub pressed: HashSet<u32>,
    /// Кнопки с залипанием / включённые фиксаторы.
    pub latched: HashSet<u32>,
    pub relay_on: HashMap<u32, bool>,
    pub led_on: HashMap<u32, bool>,
    pub warnings: Vec<String>,
    pub short_count: usize,
    /// Принятые из UART байты (для консоли).
    pub uart_tx: Vec<u8>,
    pub netlist: Option<Netlist>,
    netlist_rev: u64,
    acc: f64,
    // Аппаратный TWI-мастер (ATmega8)
    twi_phase: TwiPhase,
    twi_owned: bool,
    twi_slave: Option<u32>,
    twi_ptr_phase: bool,
    twi_fresh: bool,
}

impl Sim {
    pub fn new(chip: Chip, clock_hz: u32) -> Self {
        Sim {
            chip,
            cpu: Cpu::new(chip),
            clock_hz: clock_hz.max(1000),
            running: false,
            speed: 1.0,
            ds: HashMap::new(),
            tm: HashMap::new(),
            tm1650: HashMap::new(),
            ds1307: HashMap::new(),
            seg_display: HashMap::new(),
            kb_pressed: HashSet::new(),
            pressed: HashSet::new(),
            latched: HashSet::new(),
            relay_on: HashMap::new(),
            led_on: HashMap::new(),
            warnings: Vec::new(),
            short_count: 0,
            uart_tx: Vec::new(),
            netlist: None,
            netlist_rev: u64::MAX,
            acc: 0.0,
            twi_phase: TwiPhase::Idle,
            twi_owned: false,
            twi_slave: None,
            twi_ptr_phase: false,
            twi_fresh: false,
        }
    }

    pub fn set_clock(&mut self, hz: u32) {
        self.clock_hz = hz.clamp(1000, 40_000_000);
        self.acc = 0.0;
    }

    pub fn load_hex(&mut self, text: &str) -> Result<usize, String> {
        let n = self.cpu.load_hex(text)?;
        self.reset();
        Ok(n)
    }

    pub fn load_firmware_file(&mut self, path: &std::path::Path) -> Result<usize, String> {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let ext = path
            .extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if ext == "bin" {
            let bytes = std::fs::read(path).map_err(|e| format!("Не удалось прочитать {}: {}", name, e))?;
            self.cpu.load_bin(&bytes)?;
            self.reset();
            Ok(bytes.len())
        } else {
            let text = std::fs::read_to_string(path)
                .map_err(|e| format!("Не удалось прочитать {}: {}", name, e))?;
            let n = self.load_hex(&text)?;
            Ok(n)
        }
    }

    /// Сброс процессора и включение питания модулей (шина UART сохраняется).
    pub fn reset(&mut self) {
        self.cpu.reset();
        for ds in self.ds.values_mut() {
            ds.reset();
        }
        for tm in self.tm.values_mut() {
            tm.reset();
        }
        for t in self.tm1650.values_mut() {
            t.reset();
        }
        // DS1307 — независимая микросхема с батарейным питанием: время и регистры
        // при сбросе МК сохраняются, сбрасывается только состояние шины I2C.
        for rtc in self.ds1307.values_mut() {
            rtc.bus_reset();
        }
        self.twi_phase = TwiPhase::Idle;
        self.twi_owned = false;
        self.twi_slave = None;
        self.twi_ptr_phase = false;
        self.twi_fresh = false;
        self.pressed.clear();
        self.latched.clear();
        self.kb_pressed.clear();
        self.relay_on.clear();
        self.led_on.clear();
        self.seg_display.clear();
        self.acc = 0.0;
        self.netlist_rev = u64::MAX;
    }

    pub fn clear_uart(&mut self) {
        self.uart_tx.clear();
    }

    fn collect_tx(&mut self) {
        let bytes = self.cpu.take_tx();
        if bytes.is_empty() {
            return;
        }
        self.uart_tx.extend_from_slice(&bytes);
        let cap = 65_536usize;
        if self.uart_tx.len() > cap {
            let drop = self.uart_tx.len() - cap + 4096;
            self.uart_tx.drain(..drop);
        }
    }

    /// Передать байты в приёмник USART МК (как из внешнего терминала).
    pub fn send_uart(&mut self, data: &[u8]) {
        self.cpu.push_rx(data);
    }

    pub fn uart_text(&self) -> String {
        String::from_utf8_lossy(&self.uart_tx).to_string()
    }

    fn ensure_modules(&mut self, sch: &Schematic) {
        let mut ds_ids = HashSet::new();
        let mut tm_ids = HashSet::new();
        let mut t1650_ids = HashSet::new();
        let mut rtc_ids = HashSet::new();
        for c in &sch.components {
            match c.kind {
                CompKind::Ds18b20 => {
                    ds_ids.insert(c.id);
                }
                CompKind::Tm1637 => {
                    tm_ids.insert(c.id);
                }
                CompKind::Tm1650 { .. } => {
                    t1650_ids.insert(c.id);
                }
                CompKind::Ds1307 => {
                    rtc_ids.insert(c.id);
                }
                _ => {}
            }
        }
        self.ds.retain(|id, _| ds_ids.contains(id));
        self.tm.retain(|id, _| tm_ids.contains(id));
        self.tm1650.retain(|id, _| t1650_ids.contains(id));
        self.ds1307.retain(|id, _| rtc_ids.contains(id));
        self.pressed.retain(|id| sch.comp(*id).is_some());
        self.latched.retain(|id| sch.comp(*id).is_some());
        self.relay_on.retain(|id, _| sch.comp(*id).is_some());
        self.led_on.retain(|id, _| sch.comp(*id).is_some());
        // Нажатые клавиши матричных клавиатур — только для существующих клавиш.
        self.kb_pressed.retain(|(id, r, c)| {
            matches!(
                sch.comp(*id).map(|comp| &comp.kind),
                Some(CompKind::Keyboard { rows, cols })
                    if *r < (*rows).clamp(1, KB_ROWS_MAX) && *c < (*cols).clamp(1, KB_COLS_MAX)
            )
        });
        for c in &sch.components {
            match c.kind {
                CompKind::Ds18b20 => {
                    self.ds.entry(c.id).or_insert_with(|| Ds18b20::new(c.id));
                }
                CompKind::Tm1637 => {
                    self.tm.entry(c.id).or_insert_with(Tm1637::new);
                }
                CompKind::Tm1650 { .. } => {
                    self.tm1650.entry(c.id).or_insert_with(Tm1650::new);
                }
                CompKind::Ds1307 => {
                    self.ds1307.entry(c.id).or_insert_with(|| Ds1307::new(c.id));
                }
                _ => {}
            }
        }
    }

    fn compute_stats(&self, sch: &Schematic) -> Vec<NetStat> {
        let mut st = vec![NetStat::default(); self.netlist.as_ref().map_or(0, |n| n.num_nets)];
        let Some(nl) = self.netlist.as_ref() else {
            return st;
        };
        for c in &sch.components {
            let n = sch.pin_count(&c.kind);
            for p in 0..n {
                let net = nl.net(c.id, p);
                let contrib = match sch.pin_role(c, p) {
                    PinRole::Vcc => Contrib::High,
                    PinRole::Gnd => Contrib::Low,
                    PinRole::McuGpio(idx) => match self.cpu.pin_drive(idx) {
                        PinDrive::High => Contrib::High,
                        PinDrive::Low => Contrib::Low,
                        PinDrive::PullUp => Contrib::PullUp,
                        PinDrive::HighZ => Contrib::None,
                    },
                    PinRole::Passive => Contrib::None,
                };
                add_contrib(&mut st, net, contrib);
            }
            match c.kind {
                CompKind::Tm1637 => {
                    add_contrib(&mut st, nl.net(c.id, TM_CLK), Contrib::PullUp);
                    add_contrib(&mut st, nl.net(c.id, TM_DIO), Contrib::PullUp);
                    if self.tm.get(&c.id).map_or(false, |t| t.pull_dio_low()) {
                        add_contrib(&mut st, nl.net(c.id, TM_DIO), Contrib::Low);
                    }
                }
                CompKind::Tm1650 { .. } => {
                    add_contrib(&mut st, nl.net(c.id, TM1650_SCL), Contrib::PullUp);
                    add_contrib(&mut st, nl.net(c.id, TM1650_SDA), Contrib::PullUp);
                    if self.tm1650.get(&c.id).map_or(false, |t| t.pull_sda_low()) {
                        add_contrib(&mut st, nl.net(c.id, TM1650_SDA), Contrib::Low);
                    }
                }
                CompKind::Ds18b20 => {
                    add_contrib(&mut st, nl.net(c.id, DS_DQ), Contrib::PullUp);
                    if self.ds.get(&c.id).map_or(false, |d| d.pull_low()) {
                        add_contrib(&mut st, nl.net(c.id, DS_DQ), Contrib::Low);
                    }
                }
                CompKind::Ds1307 => {
                    // Шина I2C и выход SQW — открытый коллектор с внешними подтяжками.
                    add_contrib(&mut st, nl.net(c.id, DS1307_SDA), Contrib::PullUp);
                    add_contrib(&mut st, nl.net(c.id, DS1307_SCL), Contrib::PullUp);
                    add_contrib(&mut st, nl.net(c.id, DS1307_SQW), Contrib::PullUp);
                    if let Some(rtc) = self.ds1307.get(&c.id) {
                        if rtc.pull_sda_low() {
                            add_contrib(&mut st, nl.net(c.id, DS1307_SDA), Contrib::Low);
                        }
                        if rtc.sqw_low(self.cpu.cycles, self.clock_hz) {
                            add_contrib(&mut st, nl.net(c.id, DS1307_SQW), Contrib::Low);
                        }
                    }
                }
                _ => {}
            }
        }
        st
    }

    fn apply_levels(&mut self, sch: &Schematic, stats: &[NetStat]) {
        let Some(nl) = self.netlist.as_ref() else {
            return;
        };
        let mut gpio_levels = vec![false; self.cpu.gpio.len()];
        let mut net_ch: Vec<(usize, u8)> = Vec::new();
        if let Some(mcu) = sch.mcu() {
            let n = sch.pin_count(&mcu.kind);
            for p in 0..n {
                let Some(net) = nl.net(mcu.id, p) else {
                    continue;
                };
                match sch.pin_role(mcu, p) {
                    PinRole::McuGpio(idx) => {
                        if idx < gpio_levels.len() {
                            gpio_levels[idx] = stats.get(net).map_or(false, |s| s.level());
                        }
                    }
                    _ => {}
                }
                if let Some(ch) = sch.adc_channel(mcu, p) {
                    net_ch.push((net, ch));
                }
            }
        }
        self.cpu.apply_pin_levels(&gpio_levels);

        // Аналоговые входы: делители-потенциометры
        self.cpu.analog = [0.0; 16];
        let mut sum = [0.0f32; 16];
        let mut cnt = [0u32; 16];
        for c in &sch.components {
            if let CompKind::Pot { pos } = c.kind {
                if let Some(wn) = nl.net(c.id, POT_W) {
                    let v = 5.0 * pos.clamp(0.0, 1.0);
                    for &(net, ch) in &net_ch {
                        if net == wn {
                            sum[ch as usize] += v;
                            cnt[ch as usize] += 1;
                        }
                    }
                }
            }
        }
        for ch in 0..16 {
            if cnt[ch] > 0 {
                self.cpu.analog[ch] = sum[ch] / cnt[ch] as f32;
            }
        }
    }

    fn finish_sync(&mut self, sch: &Schematic, stats: &[NetStat]) {
        let Some(nl) = self.netlist.as_ref() else {
            return;
        };
        let mut leds: HashMap<u32, bool> = HashMap::new();
        for c in &sch.components {
            if sch.is_led(c) {
                let (Some(an), Some(kn)) = (nl.net(c.id, 0), nl.net(c.id, 1)) else {
                    continue;
                };
                let a = stats[an];
                let k = stats[kn];
                // Анод под напряжением, катод обязательно притянут к земле.
                let on = a.level() && k.lo > 0 && k.hi == 0;
                leds.insert(c.id, on);
            }
        }
        self.led_on = leds;

        // Горящие сегменты индикаторов: прямых 7-сегментных (ОК/ОА) и TM1650.
        let mut segs_map: HashMap<u32, [u8; 4]> = HashMap::new();
        for c in &sch.components {
            match &c.kind {
                CompKind::SegDisplay { common_anode } => {
                    let mut out = [0u8; 4];
                    for d in 0..4 {
                        let Some(dn) = nl.net(c.id, SEG_DIG[d]) else { continue };
                        let ds = stats[dn];
                        // Общий катод: разряд — катод (низкий), сегмент — анод (высокий).
                        // Общий анод: разряд — анод (высокий), сегмент — катод (низкий).
                        let digit_ok = if *common_anode {
                            ds.hi > 0 && ds.lo == 0
                        } else {
                            ds.lo > 0 && ds.hi == 0
                        };
                        if !digit_ok {
                            continue;
                        }
                        for s in 0..8 {
                            let Some(sn) = nl.net(c.id, s) else { continue };
                            let ss = stats[sn];
                            let seg_ok = if *common_anode {
                                ss.lo > 0 && ss.hi == 0
                            } else {
                                ss.level()
                            };
                            if seg_ok {
                                out[d] |= 1 << s;
                            }
                        }
                    }
                    segs_map.insert(c.id, out);
                }
                CompKind::Tm1650 { .. } => {
                    if let Some(t) = self.tm1650.get(&c.id) {
                        segs_map.insert(c.id, t.segments());
                    }
                }
                _ => {}
            }
        }
        self.seg_display = segs_map;

        let mut warnings = Vec::new();
        let mut shorts = 0usize;
        for (n, s) in stats.iter().enumerate() {
            if !s.conflict() {
                continue;
            }
            shorts += 1;
            let mut names: Vec<String> = Vec::new();
            for &(cid, pin) in nl.pins_in_net.get(n).map(|v| v.as_slice()).unwrap_or(&[]) {
                let Some(c) = sch.comp(cid) else { continue };
                let lay = sch.layout(c);
                let pname = lay
                    .pins
                    .get(pin)
                    .map(|g| g.name.clone())
                    .unwrap_or_else(|| format!("#{}", pin + 1));
                names.push(format!("{}.{}", c.label, pname));
            }
            names.sort();
            names.dedup();
            warnings.push(format!("КЗ (конфликт уровней): {}", names.join(" — ")));
        }
        self.warnings = warnings;
        self.short_count = shorts;
    }

    /// Полная синхронизация электрической модели и модулей со схемой.
    pub fn sync(&mut self, sch: &Schematic) {
        self.ensure_modules(sch);
        // Часы реального времени идут по тактам симуляции (кроме случая CH=1).
        let now = self.cpu.cycles;
        let hz = self.clock_hz;
        for rtc in self.ds1307.values_mut() {
            rtc.advance(now, hz);
        }
        let mut need_build = self.netlist.is_none() || self.netlist_rev != sch.rev;
        // Отложенная команда аппаратного TWI-мастера (ATmega8).
        if let Some(req) = self.cpu.take_twi_request() {
            if self.netlist.is_none() || self.netlist_rev != sch.rev {
                self.netlist = Some(build_netlist(
                    sch,
                    &self.pressed,
                    &self.latched,
                    &self.relay_on,
                    &self.kb_pressed,
                ));
            }
            self.process_twi(sch, req);
        }
        let mut outer = 0;
        loop {
            outer += 1;
            if outer > 10 {
                break;
            }
            if need_build {
                self.netlist = Some(build_netlist(
                    sch,
                    &self.pressed,
                    &self.latched,
                    &self.relay_on,
                    &self.kb_pressed,
                ));
            }
            let nl = self.netlist.as_ref().unwrap();
            let relays: Vec<(u32, Option<usize>)> = sch
                .components
                .iter()
                .filter(|c| sch.is_relay(c))
                .map(|c| (c.id, nl.net(c.id, RELAY_IN)))
                .collect();
            let dses: Vec<(u32, Option<usize>)> = sch
                .components
                .iter()
                .filter(|c| matches!(c.kind, CompKind::Ds18b20))
                .map(|c| (c.id, nl.net(c.id, DS_DQ)))
                .collect();
            let tms: Vec<(u32, Option<usize>, Option<usize>)> = sch
                .components
                .iter()
                .filter(|c| matches!(c.kind, CompKind::Tm1637))
                .map(|c| (c.id, nl.net(c.id, TM_CLK), nl.net(c.id, TM_DIO)))
                .collect();
            let t1650s: Vec<(u32, Option<usize>, Option<usize>)> = sch
                .components
                .iter()
                .filter(|c| matches!(c.kind, CompKind::Tm1650 { .. }))
                .map(|c| (c.id, nl.net(c.id, TM1650_SCL), nl.net(c.id, TM1650_SDA)))
                .collect();
            let rtcs: Vec<(u32, Option<usize>, Option<usize>)> = sch
                .components
                .iter()
                .filter(|c| matches!(c.kind, CompKind::Ds1307))
                .map(|c| (c.id, nl.net(c.id, DS1307_SDA), nl.net(c.id, DS1307_SCL)))
                .collect();

            let mut relay_changed = false;
            let mut last_stats: Vec<NetStat> = Vec::new();
            for _inner in 0..10 {
                let mut stats = self.compute_stats(sch);
                for &(id, net) in &relays {
                    let on = net.map_or(false, |n| stats[n].level());
                    let cur = self.relay_on.entry(id).or_insert(false);
                    if *cur != on {
                        *cur = on;
                        relay_changed = true;
                    }
                }
                if relay_changed {
                    last_stats = stats;
                    break;
                }
                self.apply_levels(sch, &stats);
                let now = self.cpu.cycles;
                let mut changed = false;
                // Сначала таймеры датчиков (например, снятие импульса присутствия),
                // чтобы уровни линий считались уже по новому состоянию.
                for &(id, _) in &dses {
                    if let Some(ds) = self.ds.get_mut(&id) {
                        if ds.advance(now) {
                            changed = true;
                        }
                    }
                }
                if changed {
                    stats = self.compute_stats(sch);
                    self.apply_levels(sch, &stats);
                }
                for &(id, dq) in &dses {
                    if let Some(ds) = self.ds.get_mut(&id) {
                        // Собственную подтяжку к земле исключаем только если она реально активна.
                        let own_low = ds.pull_low();
                        let ext = ext_level(&stats, dq, own_low);
                        if ds.update(now, self.clock_hz, ext) {
                            changed = true;
                        }
                    }
                }
                for &(id, clk, dio) in &tms {
                    if let Some(tm) = self.tm.get_mut(&id) {
                        let ext_clk = ext_level(&stats, clk, false);
                        let own_low = tm.pull_dio_low();
                        let ext_dio = ext_level(&stats, dio, own_low);
                        if tm.update(ext_clk, ext_dio) {
                            changed = true;
                        }
                    }
                }
                // TM1650: двухпроводной интерфейс SCL/SDA (MSB-first, ACK, чтение клавиши).
                for &(id, scl, sda) in &t1650s {
                    if let Some(t) = self.tm1650.get_mut(&id) {
                        let ext_scl = ext_level(&stats, scl, false);
                        let own_low = t.pull_sda_low();
                        let ext_sda = ext_level(&stats, sda, own_low);
                        if t.update(ext_scl, ext_sda) {
                            changed = true;
                        }
                    }
                }
                // DS1307: пофронтовый I2C-слейв для программного («бит-бэнга») I2C.
                for &(id, sda, scl) in &rtcs {
                    if let Some(rtc) = self.ds1307.get_mut(&id) {
                        let own_low = rtc.pull_sda_low();
                        let ext_sda = ext_level(&stats, sda, own_low);
                        let ext_scl = ext_level(&stats, scl, false);
                        if rtc.update_pins(ext_scl, ext_sda) {
                            changed = true;
                        }
                    }
                }
                last_stats = stats;
                if !changed {
                    break;
                }
            }
            if relay_changed {
                need_build = true;
                continue;
            }
            self.finish_sync(sch, &last_stats);
            break;
        }
        self.netlist_rev = sch.rev;
    }

    fn next_deadline(&self) -> Option<u64> {
        let now = self.cpu.cycles;
        let hz = self.clock_hz;
        self.ds
            .values()
            .filter_map(|d| d.next_deadline())
            .chain(
                self.ds1307
                    .values()
                    .filter_map(|r| r.next_sqw_deadline(now, hz)),
            )
            .min()
    }

    /// Найти DS1307, подключённый к линиям аппаратного TWI ATmega8 (PC4/SDA, PC5/SCL).
    fn twi_find_slave(&self, sch: &Schematic, addr7: u8) -> Option<u32> {
        if addr7 != DS1307_ADDR || self.cpu.chip != Chip::Atmega8 {
            return None;
        }
        let nl = self.netlist.as_ref()?;
        let mcu = sch.mcu()?;
        let sda_net = nl.net(mcu.id, MEGA8_TWI_SDA_PIN)?;
        let scl_net = nl.net(mcu.id, MEGA8_TWI_SCL_PIN)?;
        for c in &sch.components {
            if matches!(c.kind, CompKind::Ds1307)
                && nl.net(c.id, DS1307_SDA) == Some(sda_net)
                && nl.net(c.id, DS1307_SCL) == Some(scl_net)
            {
                return Some(c.id);
            }
        }
        None
    }

    /// Обработка команды аппаратного TWI-мастера (запись TWCR с TWINT=1 и TWEN=1).
    /// Реализованы состояния мастера ATmega8: START / повторный START / STOP,
    /// SLA+R/W, передача и приём байтов с ACK/NACK (коды TWSR 0x08…0x58, 0xF8).
    fn process_twi(&mut self, sch: &Schematic, req: u8) {
        const TWINT: u8 = 0x80;
        const TWEA: u8 = 0x40;
        const TWSTA: u8 = 0x20;
        const TWSTO: u8 = 0x10;
        const TWEN: u8 = 0x04;
        const TWIE: u8 = 0x01;
        let val = req;
        let sta = val & TWSTA != 0;
        let sto = val & TWSTO != 0;
        let ack = val & TWEA != 0;
        // Биты TWCR, которые остаются записанными после завершения команды.
        let kept = val & (TWEA | TWEN | TWIE);
        let presc = self.cpu.data[0x21] & 0x03;
        let mut twint = true;

        if sto {
            // STOP: мастер отпускает шину; TWINT по STOP не устанавливается.
            self.twi_phase = TwiPhase::Idle;
            self.twi_owned = false;
            self.twi_slave = None;
            self.twi_ptr_phase = false;
            self.twi_fresh = false;
            self.cpu.data[0x21] = 0xF8 | presc;
            self.cpu.data[0x56] = kept;
            return;
        }
        if sta {
            let repeated = self.twi_owned;
            self.twi_owned = true;
            self.twi_phase = TwiPhase::Addr;
            self.twi_slave = None;
            self.twi_fresh = !repeated;
            let start_status = if repeated { 0x10 } else { 0x08 };
            self.cpu.data[0x21] = start_status | presc;
            self.cpu.data[0x56] = TWINT | kept;
            return;
        }
        let status: u8;
        match self.twi_phase {
            TwiPhase::Addr => {
                let byte = self.cpu.data[0x23];
                let addr7 = byte >> 1;
                let read = byte & 1 != 0;
                if let Some(id) = self.twi_find_slave(sch, addr7) {
                    self.twi_slave = Some(id);
                    self.twi_ptr_phase = true;
                    if self.twi_fresh {
                        self.twi_fresh = false;
                        if let Some(rtc) = self.ds1307.get_mut(&id) {
                            rtc.transactions += 1;
                        }
                    }
                    if read {
                        status = 0x40; // SLA+R, ACK
                        self.twi_phase = TwiPhase::Mrx;
                    } else {
                        status = 0x18; // SLA+W, ACK
                        self.twi_phase = TwiPhase::Mtx;
                    }
                } else {
                    status = if read { 0x48 } else { 0x20 }; // SLA+R/W, NACK
                    self.twi_phase = TwiPhase::Done;
                }
            }
            TwiPhase::Mtx => {
                let byte = self.cpu.data[0x23];
                let id = self.twi_slave;
                let ok = if let Some(rtc) = id.and_then(|i| self.ds1307.get_mut(&i)) {
                    if self.twi_ptr_phase {
                        // Первый байт после SLA+W — указатель регистров DS1307.
                        rtc.set_pointer(byte);
                        self.twi_ptr_phase = false;
                    } else {
                        rtc.write_inc(byte);
                    }
                    true
                } else {
                    false
                };
                if ok {
                    status = 0x28; // данные переданы, ACK получен
                } else {
                    status = 0x30; // данные переданы, NACK
                    self.twi_phase = TwiPhase::Done;
                }
            }
            TwiPhase::Mrx => {
                let id = self.twi_slave;
                let byte = if let Some(rtc) = id.and_then(|i| self.ds1307.get_mut(&i)) {
                    rtc.read_inc()
                } else {
                    0xFF
                };
                self.cpu.data[0x23] = byte;
                if ack {
                    status = 0x50; // данные приняты, отправлен ACK
                } else {
                    status = 0x58; // данные приняты, отправлен NACK (последний байт)
                    self.twi_phase = TwiPhase::Done;
                }
            }
            TwiPhase::Idle | TwiPhase::Done => {
                // Команда без START/STOP, когда мастер не адресован.
                status = 0xF8;
                self.twi_phase = TwiPhase::Idle;
                self.twi_owned = false;
                self.twi_slave = None;
                twint = false;
            }
        }
        self.cpu.data[0x21] = status | presc;
        let mut twcr = kept;
        if twint {
            twcr |= TWINT;
        }
        self.cpu.data[0x56] = twcr;
    }

    /// Выполнить одну инструкцию с обновлением модулей и UART.
    pub fn step(&mut self, sch: &Schematic) {
        self.sync(sch);
        self.cpu.pin_dirty = false;
        self.cpu.step();
        self.sync(sch);
        self.collect_tx();
    }

    /// Запуск на бюджет тактов; остановка на точке останова (адрес в словах).
    pub fn run(&mut self, sch: &Schematic, budget: u64, bps: &BTreeSet<usize>) -> RunStop {
        self.sync(sch);
        let target = self.cpu.cycles.saturating_add(budget.max(1));
        let mut executed: u64 = 0;
        loop {
            if self.cpu.cycles >= target {
                self.collect_tx();
                return RunStop::Budget;
            }
            if executed > 0 && bps.contains(&self.cpu.pc) {
                self.collect_tx();
                return RunStop::Breakpoint;
            }
            let dl = match self.next_deadline() {
                Some(d) if d <= self.cpu.cycles => {
                    self.sync(sch);
                    self.collect_tx();
                    continue;
                }
                Some(d) => d.min(target),
                None => target,
            };
            while self.cpu.cycles < dl {
                if executed > 0 && bps.contains(&self.cpu.pc) {
                    self.collect_tx();
                    return RunStop::Breakpoint;
                }
                self.cpu.step();
                executed += 1;
                if self.cpu.pin_dirty {
                    self.cpu.pin_dirty = false;
                    // Точная синхронизация в момент смены уровней на выводах
                    self.sync(sch);
                    self.collect_tx();
                    break;
                }
            }
            if self.cpu.cycles >= dl && self.next_deadline().map_or(false, |d| d <= self.cpu.cycles) {
                self.sync(sch);
                self.collect_tx();
            }
        }
    }

    /// Продвинуть симуляцию на dt секунд реального времени (при running = true).
    pub fn advance_time(&mut self, sch: &Schematic, dt: f64) {
        if !self.running {
            self.acc = 0.0;
            return;
        }
        let hz = self.clock_hz as f64;
        let dt = dt.clamp(0.0, 0.25);
        self.acc += dt * hz * (self.speed.clamp(0.01, MAX_SPEED) as f64);
        // Ограничение: не более 0.15 с машинного времени за кадр
        let max_c = 0.15 * hz;
        if self.acc > max_c {
            self.acc = max_c;
        }
        let budget = self.acc as u64;
        if budget == 0 {
            self.sync(sch);
            return;
        }
        self.acc -= budget as f64;
        let empty = BTreeSet::new();
        let stop = self.run(sch, budget, &empty);
        if let RunStop::Breakpoint = stop {
            self.running = false;
        }
    }

    /// Нажатие/отпускание кнопки (для кнопок с залипанием — переключение при нажатии).
    pub fn set_button(&mut self, sch: &Schematic, id: u32, down: bool) {
        let Some(c) = sch.comp(id) else { return };
        if !sch.is_button(c) {
            return;
        }
        if sch.is_latching_button(c) {
            if down {
                if !self.latched.remove(&id) {
                    self.latched.insert(id);
                }
            }
        } else if down {
            self.pressed.insert(id);
        } else {
            self.pressed.remove(&id);
        }
        // Замыкание контактов кнопки меняет топологию нетлиста
        self.netlist_rev = u64::MAX;
        self.sync(sch);
    }

    /// Нажать/отпустить клавишу на клавиатуре TM1650 (строка KI 0…6, столбец DIG 0…3).
    pub fn set_tm1650_key(&mut self, id: u32, row: u8, col: u8, down: bool) {
        if let Some(t) = self.tm1650.get_mut(&id) {
            t.set_key(row, col, down);
        }
    }

    /// Нажать/отпустить клавишу матричной клавиатуры (row, col — с нуля).
    pub fn set_keyboard_key(&mut self, sch: &Schematic, id: u32, row: u8, col: u8, down: bool) {
        let Some(CompKind::Keyboard { rows, cols }) = sch.comp(id).map(|c| &c.kind) else {
            return;
        };
        let rows_n = (*rows).clamp(1, KB_ROWS_MAX);
        let cols_n = (*cols).clamp(1, KB_COLS_MAX);
        if row >= rows_n || col >= cols_n {
            return;
        }
        let key = (id, row, col);
        if down {
            if !self.kb_pressed.insert(key) {
                return;
            }
        } else if !self.kb_pressed.remove(&key) {
            return;
        }
        // Замыкание контактов клавиши меняет топологию нетлиста.
        self.netlist_rev = u64::MAX;
        self.sync(sch);
    }

    /// Отпустить все кнопки и клавиши (например, при смене режима кнопки).
    pub fn release_all_buttons(&mut self, sch: &Schematic) {
        let mut changed = false;
        if !self.pressed.is_empty() {
            self.pressed.clear();
            changed = true;
        }
        if !self.kb_pressed.is_empty() {
            self.kb_pressed.clear();
            changed = true;
        }
        for t in self.tm1650.values_mut() {
            t.release_keys();
        }
        if changed {
            self.netlist_rev = u64::MAX;
            self.sync(sch);
        }
    }

    /// Изменить уставку температуры датчика (применится при следующем Convert T).
    pub fn set_ds_temp(&mut self, id: u32, temp_c: f32) {
        if let Some(ds) = self.ds.get_mut(&id) {
            ds.temp_c = temp_c.clamp(-55.0, 125.0);
        }
    }

    /// Сигналы на всех выводах всех компонентов схемы (один расчёт на кадр).
    pub fn pin_signals(&self, sch: &Schematic) -> HashMap<(u32, usize), PinSignal> {
        let stats = self.compute_stats(sch);
        let Some(nl) = self.netlist.as_ref() else {
            return HashMap::new();
        };
        let mut map = HashMap::new();
        for c in &sch.components {
            let n = sch.pin_count(&c.kind);
            for p in 0..n {
                let Some(net) = nl.net(c.id, p) else { continue };
                let Some(s) = stats.get(net) else { continue };
                let hi = s.hi > 0;
                let lo = s.lo > 0;
                map.insert(
                    (c.id, p),
                    PinSignal {
                        level: s.level(),
                        high_drive: hi && !lo,
                        low_drive: lo && !hi,
                        pull_up: !hi && !lo && s.weak_hi > 0,
                        conflict: s.conflict(),
                    },
                );
            }
        }
        map
    }

    /// Сводка по модулям для панели «Данные модулей».
    pub fn module_rows(&self, sch: &Schematic) -> Vec<(String, String, String)> {
        let mut rows = Vec::new();
        for c in &sch.components {
            match &c.kind {
                CompKind::Ds18b20 => {
                    if let Some(ds) = self.ds.get(&c.id) {
                        rows.push((
                            format!("{} (DS18B20)", c.label),
                            format!("{:.1} °C", ds.temp_c),
                            format!(
                                "измерено {:.2} °C, сбросов {}, чтений {}, CRC {}",
                                ds.scratch_temp_c(),
                                ds.reset_count,
                                ds.read_count,
                                if ds.last_error_read { "ошибка" } else { "ок" }
                            ),
                        ));
                    }
                }
                CompKind::Tm1637 => {
                    if let Some(tm) = self.tm.get(&c.id) {
                        rows.push((
                            format!("{} (TM1637)", c.label),
                            format!("«{}»", tm.text()),
                            format!(
                                "{} {}, яркость {}, байт принято {}",
                                if tm.on { "вкл" } else { "выкл" },
                                if tm.auto_inc { "автоинкр." } else { "фикс. адрес" },
                                tm.brightness,
                                tm.bytes_rx
                            ),
                        ));
                    }
                }
                CompKind::Ds1307 => {
                    if let Some(rtc) = self.ds1307.get(&c.id) {
                        rows.push((
                            format!("{} (DS1307)", c.label),
                            rtc.datetime_string(),
                            format!(
                                "{}, I2C 0x68, записей {}, чтений {}",
                                if rtc.halted {
                                    "часы остановлены (CH=1)"
                                } else {
                                    "часы идут"
                                },
                                rtc.writes,
                                rtc.reads
                            ),
                        ));
                    }
                }
                CompKind::SegDisplay { common_anode } => {
                    let segs = self.seg_display.get(&c.id).copied().unwrap_or([0; 4]);
                    let text = segs_text(segs);
                    let lit: u32 = segs.iter().map(|b| b.count_ones()).sum();
                    rows.push((
                        format!("{} (7-сегм. индикатор)", c.label),
                        if text.is_empty() {
                            "—".into()
                        } else {
                            format!("«{}»", text)
                        },
                        format!(
                            "{}, горит сегментов {} из 32",
                            if *common_anode { "общий анод" } else { "общий катод" },
                            lit
                        ),
                    ));
                }
                CompKind::Tm1650 { keyboard } => {
                    if let Some(t) = self.tm1650.get(&c.id) {
                        let keys = if *keyboard {
                            match t.pressed_code() {
                                Some(k) => format!(", клавиатура: нажата 0x{:02X}", k),
                                None => ", клавиатура 4×7".into(),
                            }
                        } else {
                            String::new()
                        };
                        rows.push((
                            format!("{} (TM1650)", c.label),
                            format!("«{}»", t.text()),
                            format!(
                                "{}, яркость {}/8, {} сегм., байт принято {}{}",
                                if t.display_on() { "вкл" } else { "выкл" },
                                t.bright_level(),
                                if t.seg7() { "7" } else { "8" },
                                t.bytes_rx,
                                keys
                            ),
                        ));
                    }
                }
                CompKind::Keyboard { rows: kr, cols: kc } => {
                    let rn = (*kr).clamp(1, KB_ROWS_MAX);
                    let cn = (*kc).clamp(1, KB_COLS_MAX);
                    let mut down: Vec<String> = self
                        .kb_pressed
                        .iter()
                        .filter(|(cid, _, _)| *cid == c.id)
                        .map(|(_, r, col)| format!("R{}–C{}", r + 1, col + 1))
                        .collect();
                    down.sort();
                    rows.push((
                        format!("{} (клавиатура)", c.label),
                        format!("{}×{} ({} клавиш)", rn, cn, rn as u16 * cn as u16),
                        if down.is_empty() {
                            "нет нажатых клавиш".into()
                        } else {
                            format!("нажато: {}", down.join(", "))
                        },
                    ));
                }
                CompKind::Pot { pos } => {
                    rows.push((
                        format!("{} (потенциометр)", c.label),
                        format!("{:.0}%", pos * 100.0),
                        format!("{:.2} В на движке", pos * 5.0),
                    ));
                }
                CompKind::Relay => {
                    let on = self.relay_on.get(&c.id).copied().unwrap_or(false);
                    rows.push((
                        format!("{} (реле)", c.label),
                        if on { "включено".into() } else { "выключено".into() },
                        "COM–NO / COM–NC".into(),
                    ));
                }
                CompKind::Button { latching } => {
                    let on = self.pressed.contains(&c.id) || self.latched.contains(&c.id);
                    rows.push((
                        format!("{} (кнопка)", c.label),
                        if on { "нажата".into() } else { "отпущена".into() },
                        if *latching { "с залипанием".into() } else { "без фиксации".into() },
                    ));
                }
                CompKind::Led { .. } => {
                    let on = self.led_on.get(&c.id).copied().unwrap_or(false);
                    rows.push((
                        format!("{} (светодиод)", c.label),
                        if on { "горит".into() } else { "погашен".into() },
                        String::new(),
                    ));
                }
                CompKind::Custom { def } => {
                    if let Some(d) = sch.custom_def(def) {
                        match &d.kind {
                            CustomKind::Indicator { .. } => {
                                let on = self.led_on.get(&c.id).copied().unwrap_or(false);
                                rows.push((
                                    format!("{} (индикатор · {})", c.label, d.name),
                                    if on { "горит".into() } else { "погашен".into() },
                                    "пользовательский модуль".into(),
                                ));
                            }
                            CustomKind::Button => {
                                let on = self.pressed.contains(&c.id) || self.latched.contains(&c.id);
                                rows.push((
                                    format!("{} (кнопка · {})", c.label, d.name),
                                    if on { "нажата".into() } else { "отпущена".into() },
                                    "пользовательский модуль".into(),
                                ));
                            }
                            CustomKind::Relay => {
                                let on = self.relay_on.get(&c.id).copied().unwrap_or(false);
                                rows.push((
                                    format!("{} (реле · {})", c.label, d.name),
                                    if on { "включено".into() } else { "выключено".into() },
                                    "пользовательский модуль".into(),
                                ));
                            }
                            CustomKind::Connector { pins } => {
                                rows.push((
                                    format!("{} (разъём · {})", c.label, d.name),
                                    format!("{} выв.", pins),
                                    "пассивный клеммник".into(),
                                ));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_and_led_network() {
        let mut sch = Schematic::default();
        let mcu = sch.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
        let btn = sch.add_component(CompKind::Button { latching: false }, [300.0, 100.0]);
        let led = sch.add_component(CompKind::Led { color: [255, 0, 0] }, [300.0, 200.0]);
        // PB0 (pin 4) -> кнопка -> GND (pin 3)
        sch.add_wire(PinRef { comp: mcu, pin: 4 }, PinRef { comp: btn, pin: 0 });
        sch.add_wire(PinRef { comp: btn, pin: 1 }, PinRef { comp: mcu, pin: 3 });
        // PB1 (pin 5) -> анод, катод -> GND
        sch.add_wire(PinRef { comp: mcu, pin: 5 }, PinRef { comp: led, pin: 0 });
        sch.add_wire(PinRef { comp: led, pin: 1 }, PinRef { comp: mcu, pin: 3 });
        let mut sim = Sim::new(Chip::Attiny13, 1_200_000);
        // PB0 = выход 1: замыкание на GND через кнопку даёт конфликт уровней (КЗ)
        sim.cpu.data[0x37] = 0x01; // DDRB
        sim.cpu.data[0x38] = 0x01; // PORTB
        sim.sync(&sch);
        assert_eq!(sim.short_count, 0);
        sim.set_button(&sch, btn, true);
        assert!(sim.short_count > 0, "ожидается предупреждение о КЗ");
        sim.set_button(&sch, btn, false);
        assert_eq!(sim.short_count, 0);
        // PB1 как выход = 1, катод на GND -> светодиод горит
        sim.cpu.data[0x37] = 0x02;
        sim.cpu.data[0x38] = 0x02;
        sim.sync(&sch);
        assert_eq!(sim.led_on.get(&led).copied(), Some(true));
        sim.cpu.data[0x38] = 0;
        sim.sync(&sch);
        assert_eq!(sim.led_on.get(&led).copied(), Some(false));
    }
}
