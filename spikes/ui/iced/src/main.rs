//! cadApp UI bake-off (task 1.11a): iced 0.14 mock screen.
//! Env: THEME=light|dark, RUN_SECS=N, PAUSE=1, SELFTEST=1.
mod cube;
mod icons;
mod metrics;
mod scrub;
mod selftest;

use iced::border::Radius;
use iced::font::{Family, Weight};
use iced::keyboard::{self, key::Named, Key};
use iced::widget::{
    button, column, container, mouse_area, opaque, row, rule, scrollable, shader, space, stack, svg, text,
    text_input, tooltip, Column, Row,
};
use iced::{
    event, time, window, Alignment, Background, Border, Color, Element, Event, Font, Length, Padding,
    Shadow, Subscription, Task, Theme, Vector,
};
use std::time::{Duration, Instant};

pub const SF: Font = Font { family: Family::Name("System Font"), ..Font::DEFAULT };
const SF_MED: Font = Font { weight: Weight::Medium, ..SF };
const SF_SEMI: Font = Font { weight: Weight::Semibold, ..SF };
const TOOLBAR_H: f32 = 52.0;
const SIDEBAR_W: f32 = 248.0;
const INSPECTOR_W: f32 = 288.0;
const STATUS_H: f32 = 26.0;

// ------------------------------------------------------------------ model

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Sketch,
    Line,
    Rect,
    Circle,
    Extrude,
    Revolve,
    Fillet,
    Hole,
    Measure,
}

struct ToolDef {
    tool: Tool,
    name: &'static str,
    key: char,
    icon: fn() -> svg::Handle,
}

const TOOLS: &[ToolDef] = &[
    ToolDef { tool: Tool::Select, name: "Select", key: 'V', icon: icons::select },
    ToolDef { tool: Tool::Sketch, name: "Sketch", key: 'S', icon: icons::sketch },
    ToolDef { tool: Tool::Line, name: "Line", key: 'L', icon: icons::line },
    ToolDef { tool: Tool::Rect, name: "Rectangle", key: 'R', icon: icons::rect },
    ToolDef { tool: Tool::Circle, name: "Circle", key: 'C', icon: icons::circle },
    ToolDef { tool: Tool::Extrude, name: "Extrude", key: 'E', icon: icons::extrude },
    ToolDef { tool: Tool::Revolve, name: "Revolve", key: 'Y', icon: icons::revolve },
    ToolDef { tool: Tool::Fillet, name: "Fillet", key: 'F', icon: icons::fillet },
    ToolDef { tool: Tool::Hole, name: "Hole", key: 'H', icon: icons::hole },
    ToolDef { tool: Tool::Measure, name: "Measure", key: 'M', icon: icons::measure },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Model,
    Sketch,
    Print,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThemeChoice {
    Auto,
    Light,
    Dark,
}

struct TreeItem {
    name: &'static str,
    depth: u16,
    icon: fn() -> svg::Handle,
    expanded: Option<bool>,
}

const TREE: &[TreeItem] = &[
    TreeItem { name: "Origin", depth: 0, icon: icons::origin, expanded: Some(false) },
    TreeItem { name: "Base Plane", depth: 0, icon: icons::plane, expanded: None },
    TreeItem { name: "Sketch 1", depth: 0, icon: icons::sketch, expanded: None },
    TreeItem { name: "Extrude 1", depth: 0, icon: icons::extrude, expanded: Some(true) },
    TreeItem { name: "Sketch 2", depth: 1, icon: icons::sketch, expanded: None },
    TreeItem { name: "Pocket 1", depth: 0, icon: icons::pocket, expanded: None },
    TreeItem { name: "Fillet 1", depth: 0, icon: icons::fillet, expanded: None },
    TreeItem { name: "Hole 1", depth: 0, icon: icons::hole, expanded: None },
    TreeItem { name: "Chamfer 1", depth: 0, icon: icons::chamfer, expanded: None },
    TreeItem { name: "Mirror 1", depth: 0, icon: icons::mirror, expanded: None },
];

const FIELDS: [&str; 4] = ["Width", "Depth", "Height", "Fillet radius"];

struct Field {
    value: f64,
    edit: String,
}

const COMMANDS: &[(&str, &str)] = &[
    ("New Sketch", "S"),
    ("Extrude", "E"),
    ("Fillet Edges", "F"),
    ("Measure", "M"),
    ("Export STL…", "⇧⌘E"),
    ("Open in Slicer", "⌘P"),
    ("Toggle Theme", "⇧⌘L"),
];

struct App {
    tool: Tool,
    mode: Mode,
    theme_choice: ThemeChoice,
    system_dark: bool,
    selected: usize,
    fields: [Field; 4],
    scrub: Option<usize>,
    palette_open: bool,
    query: String,
    yaw: f32,
    pitch: f32,
    spin: f32,
    last_frame: Option<Instant>,
    paused: bool,
    window: Option<window::Id>,
    run_secs: Option<f64>,
    test: Option<SelfTest>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Tool(Tool),
    Mode(Mode),
    ThemeChoice(ThemeChoice),
    SystemTheme(iced::theme::Mode),
    Select(usize),
    FieldInput(usize, String),
    FieldSubmit(usize),
    ScrubStart(usize),
    Scrub(usize, f32),
    ScrubEnd,
    Orbit(f32, f32),
    Frame(Instant),
    TogglePalette,
    ClosePalette,
    Query(String),
    RunCommand(usize),
    WindowOpened(window::Id),
    Tick(Instant),
    SelfTestProbe(&'static str, Option<iced::Rectangle>),
    Resized,
    SelfTestPosted(Result<(), String>),
    Nop,
}

// ------------------------------------------------------------------ self-test state

struct SelfTest {
    step: usize,
    wait: u32,
    yaw0: f32,
    width0: f64,
    viewport: Option<iced::Rectangle>,
    scrub_label: Option<iced::Rectangle>,
    tool_button: Option<iced::Rectangle>,
    done: Vec<String>,
}

const SHORTCUT_TESTS: &[(&str, u16, Tool)] = &[
    ("e", 14, Tool::Extrude),
    ("l", 37, Tool::Line),
    ("f", 3, Tool::Fillet),
    ("m", 46, Tool::Measure),
    ("v", 9, Tool::Select),
];

fn main() -> iced::Result {
    metrics::start();
    let size = iced::Size::new(1440.0, 900.0);
    iced::application(App::boot, App::update, App::view)
        .title("Bracket — cadApp (iced)")
        .theme(App::theme)
        .subscription(App::subscription)
        .default_font(SF)
        .antialiasing(true)
        .window(window::Settings {
            size,
            min_size: Some(iced::Size::new(1000.0, 640.0)),
            platform_specific: window::settings::PlatformSpecific {
                title_hidden: true,
                titlebar_transparent: true,
                fullsize_content_view: true,
            },
            ..Default::default()
        })
        .run()
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}

impl App {
    fn boot() -> (Self, Task<Message>) {
        let theme_choice = match env("THEME").as_deref() {
            Some("light") => ThemeChoice::Light,
            Some("dark") => ThemeChoice::Dark,
            _ => ThemeChoice::Auto,
        };
        let vals = [40.0, 24.0, 12.0, 2.0];
        let app = App {
            tool: Tool::Select,
            mode: Mode::Model,
            theme_choice,
            system_dark: false,
            selected: 3,
            fields: vals.map(|v| Field { value: v, edit: format!("{v:.2}") }),
            scrub: None,
            palette_open: env("SHOW_PALETTE").is_some(),
            query: String::new(),
            yaw: 0.65,
            pitch: 0.42,
            spin: 0.0,
            last_frame: None,
            paused: env("PAUSE").is_some_and(|v| v == "1"),
            window: None,
            run_secs: env("RUN_SECS").and_then(|s| s.parse().ok()),
            test: env("SELFTEST").filter(|v| v == "1").map(|_| SelfTest {
                step: 0,
                wait: 0,
                yaw0: 0.0,
                width0: 0.0,
                viewport: None,
                scrub_label: None,
                tool_button: None,
                done: Vec::new(),
            }),
        };
        let tasks = Task::batch([
            iced::system::theme().map(Message::SystemTheme),
            window::latest().map(|id| id.map(Message::WindowOpened).unwrap_or(Message::Nop)),
        ]);
        (app, tasks)
    }

    fn dark(&self) -> bool {
        match self.theme_choice {
            ThemeChoice::Auto => self.system_dark,
            ThemeChoice::Light => false,
            ThemeChoice::Dark => true,
        }
    }

    fn pal(&self) -> Pal {
        if self.dark() {
            Pal::dark()
        } else {
            Pal::light()
        }
    }

    fn theme(&self) -> Option<Theme> {
        let p = self.pal();
        Some(Theme::custom(
            if self.dark() { "cad-dark" } else { "cad-light" }.to_string(),
            iced::theme::Palette {
                background: p.content,
                text: p.text,
                primary: p.accent,
                success: Color::from_rgb8(0x34, 0xC7, 0x59),
                warning: Color::from_rgb8(0xFF, 0x9F, 0x0A),
                danger: Color::from_rgb8(0xFF, 0x3B, 0x30),
            },
        ))
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            event::listen_with(on_event),
            iced::system::theme_changes().map(Message::SystemTheme),
            window::resize_events().map(|_| Message::Resized),
        ];
        if !self.paused {
            subs.push(window::frames().map(Message::Frame));
        }
        if self.test.is_some() || self.run_secs.is_some() {
            subs.push(time::every(Duration::from_millis(120)).map(Message::Tick));
        }
        Subscription::batch(subs)
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Tool(t) => self.tool = t,
            Message::Mode(m) => self.mode = m,
            Message::ThemeChoice(c) => self.theme_choice = c,
            Message::SystemTheme(m) => self.system_dark = m == iced::theme::Mode::Dark,
            Message::Select(i) => self.selected = i,
            Message::FieldInput(i, s) => self.fields[i].edit = s,
            Message::FieldSubmit(i) => {
                let f = &mut self.fields[i];
                if let Ok(v) = f.edit.trim().trim_end_matches("mm").trim().parse::<f64>() {
                    f.value = v.max(0.0);
                }
                f.edit = format!("{:.2}", f.value);
            }
            Message::ScrubStart(i) => self.scrub = Some(i),
            Message::Scrub(i, dx) => {
                // 0.1 mm per point, 0.01 mm resolution.
                let f = &mut self.fields[i];
                f.value = (((f.value + dx as f64 * 0.1) * 100.0).round() / 100.0).max(0.0);
                f.edit = format!("{:.2}", f.value);
            }
            Message::ScrubEnd => self.scrub = None,
            Message::Orbit(dx, dy) => {
                if env("TRACE_EVENTS").is_some() { eprintln!("orbit {dx} {dy} yaw={}", self.yaw); }
                self.yaw -= dx * 0.008;
                self.pitch = (self.pitch + dy * 0.008).clamp(-1.4, 1.4);
            }
            Message::Frame(now) => {
                if let Some(last) = self.last_frame {
                    self.spin += (now - last).as_secs_f32() * 0.5;
                }
                self.last_frame = Some(now);
            }
            Message::TogglePalette => {
                self.palette_open = !self.palette_open;
                self.query.clear();
                if self.palette_open {
                    return iced::widget::operation::focus("palette-input");
                }
            }
            Message::ClosePalette => self.palette_open = false,
            Message::Query(q) => self.query = q,
            Message::RunCommand(i) => {
                self.palette_open = false;
                match i {
                    0 => self.tool = Tool::Sketch,
                    1 => self.tool = Tool::Extrude,
                    2 => self.tool = Tool::Fillet,
                    3 => self.tool = Tool::Measure,
                    6 => {
                        self.theme_choice = if self.dark() { ThemeChoice::Light } else { ThemeChoice::Dark }
                    }
                    _ => {}
                }
            }
            Message::WindowOpened(id) => {
                self.window = Some(id);
                return self.fix_traffic_lights();
            }
            Message::Tick(_) => {
                if let Some(secs) = self.run_secs {
                    if metrics::since_start_ms() / 1000.0 >= secs {
                        metrics::summary();
                        return iced::exit();
                    }
                }
                return self.selftest_tick();
            }
            Message::SelfTestProbe(tag, r) => {
                if let Some(t) = self.test.as_mut() {
                    match tag {
                        "viewport" => t.viewport = r,
                        "scrub-0" => t.scrub_label = r,
                        _ => t.tool_button = r,
                    }
                }
            }
            Message::Resized => return self.fix_traffic_lights(),
            Message::SelfTestPosted(r) => {
                if let Err(e) = r {
                    return fail(&format!("posting events failed: {e}"));
                }
            }
            Message::Nop => {}
        }
        Task::none()
    }


    fn fix_traffic_lights(&self) -> Task<Message> {
        let Some(id) = self.window else { return Task::none() };
        window::run(id, |w| {
            use raw_window_handle::RawWindowHandle;
            if let Ok(h) = w.window_handle() {
                if let RawWindowHandle::AppKit(a) = h.as_raw() {
                    selftest::center_traffic_lights(a.ns_view.as_ptr(), TOOLBAR_H as f64);
                }
            }
        })
        .map(|_| Message::Nop)
    }

    fn post(&self, events: Vec<selftest::Synth>) -> Task<Message> {
        let Some(id) = self.window else { return Task::none() };
        window::run(id, move |w| {
            use raw_window_handle::RawWindowHandle;
            let h = w.window_handle().map_err(|e| e.to_string())?;
            match h.as_raw() {
                RawWindowHandle::AppKit(a) => selftest::post(a.ns_view.as_ptr(), &events),
                _ => Err("not an AppKit window".into()),
            }
        })
        .map(Message::SelfTestPosted)
    }

    fn selftest_tick(&mut self) -> Task<Message> {
        let Some(mut t) = self.test.take() else { return Task::none() };
        let task = self.selftest_step(&mut t);
        self.test = Some(t);
        task
    }

    fn selftest_step(&mut self, t: &mut SelfTest) -> Task<Message> {
        if t.wait > 0 {
            t.wait -= 1;
            return Task::none();
        }
        if metrics::since_start_ms() > 30_000.0 {
            return fail(&format!("timeout at step {} (passed: {:?})", t.step, t.done));
        }
        let step = t.step;
        t.step += 1;
        t.wait = 2; // ~240 ms between steps so posted events are fully processed
        let n_keys = SHORTCUT_TESTS.len();
        match step {
            0 => {
                if !metrics::FIRST_FRAME.load(std::sync::atomic::Ordering::SeqCst) || self.window.is_none() {
                    t.step = 0;
                    return Task::none();
                }
                Task::batch([find_task("viewport"), find_task("scrub-0"), find_task("tool-Revolve")])
            }
            1 => Task::none(),
            2 => {
                let (Some(vp), Some(_), Some(_)) = (t.viewport, t.scrub_label, t.tool_button) else {
                    return fail("could not locate viewport / scrub label via selector");
                };
                t.yaw0 = self.yaw;
                let c = vp.center();
                let (from, to) = ((c.x as f64 - 100.0, c.y as f64), (c.x as f64 + 140.0, c.y as f64 + 50.0));
                self.post(vec![selftest::Synth::Drag { from, to, steps: 12 }])
            }
            3 => {
                let d = (self.yaw - t.yaw0).abs();
                if d < 0.5 {
                    return fail(&format!("orbit drag did not change yaw enough (dyaw={d:.3})"));
                }
                t.done.push(format!("orbit dyaw={d:.2}rad"));
                self.post(vec![selftest::Synth::Key { chars: "k", code: 40, cmd: true }])
            }
            4 => {
                if !self.palette_open {
                    return fail("cmd+K did not open the palette");
                }
                t.done.push("cmd+K palette".into());
                self.post(vec![selftest::Synth::Key { chars: "\u{1b}", code: 53, cmd: false }])
            }
            s if s >= 5 && s < 5 + 2 * n_keys + 1 => {
                if s == 5 && self.palette_open {
                    return fail("Escape did not close the palette");
                }
                let k = s - 5;
                if k % 2 == 1 {
                    let (c, _, want) = SHORTCUT_TESTS[k / 2];
                    if self.tool != want {
                        return fail(&format!("shortcut '{c}' -> {:?}, expected {want:?}", self.tool));
                    }
                    t.done.push(format!("key {c}->{want:?}"));
                    Task::none()
                } else if k / 2 < n_keys {
                    let (c, code, _) = SHORTCUT_TESTS[k / 2];
                    t.wait = 1;
                    self.post(vec![selftest::Synth::Key { chars: c, code, cmd: false }])
                } else {
                    Task::none()
                }
            }
            s if s == 5 + 2 * n_keys + 1 => {
                let Some(r) = t.scrub_label else { return Task::none() };
                t.width0 = self.fields[0].value;
                let c = r.center();
                let from = (c.x as f64, c.y as f64);
                self.post(vec![selftest::Synth::Drag { from, to: (from.0 + 60.0, from.1), steps: 10 }])
            }
            s if s == 5 + 2 * n_keys + 2 => {
                let d = self.fields[0].value - t.width0;
                if d.abs() < 1.0 {
                    return fail(&format!("scrub did not change Width (delta={d:.2})"));
                }
                t.done.push(format!("scrub Width {:.2}->{:.2}", t.width0, self.fields[0].value));
                let c = t.tool_button.map(|r| r.center()).unwrap_or_default();
                self.post(vec![selftest::Synth::Click { at: (c.x as f64, c.y as f64) }])
            }
            s if s == 5 + 2 * n_keys + 3 => {
                if self.tool != Tool::Revolve {
                    return fail(&format!("clicking the Revolve toolbar button gave {:?}", self.tool));
                }
                t.done.push("toolbar click->Revolve".into());
                println!("SELFTEST PASS ({})", t.done.join("; "));
                metrics::summary();
                iced::exit()
            }
            _ => Task::none(),
        }
    }

    // -------------------------------------------------------------- view

    fn view(&self) -> Element<'_, Message> {
        let p = self.pal();
        let body = row![
            self.sidebar(&p),
            rule::vertical(1).style(move |_| hairline(p.border)),
            self.viewport(&p),
            rule::vertical(1).style(move |_| hairline(p.border)),
            self.inspector(&p),
        ]
        .height(Length::Fill);
        let main = column![
            self.toolbar(&p),
            rule::horizontal(1).style(move |_| hairline(p.border)),
            body,
            rule::horizontal(1).style(move |_| hairline(p.border)),
            self.status_bar(&p),
        ];
        let mut layers = stack![container(main).style(move |_| bg(p.content))];
        if self.palette_open {
            layers = layers.push(self.palette(&p));
        }
        layers.into()
    }

    fn toolbar(&self, p: &Pal) -> Element<'_, Message> {
        let p = *p;
        let mut tools = Row::new().spacing(2).align_y(Alignment::Center);
        for (i, d) in TOOLS.iter().enumerate() {
            if i == 1 || i == 5 || i == 9 {
                tools = tools.push(
                    container(space().width(1).height(20))
                        .style(move |_| bg(p.border))
                        .padding(Padding::ZERO),
                );
                tools = tools.push(space().width(4));
            }
            let active = self.tool == d.tool;
            let b = button(
                svg((d.icon)())
                    .width(18)
                    .height(18)
                    .style(move |_, _| svg::Style { color: Some(if active { p.accent } else { p.icon }) }),
            )
            .padding([7, 9])
            .on_press(Message::Tool(d.tool))
            .style(move |_, s| icon_button(&p, s, active));
            tools = tools.push(container(tip(b, d.name, &d.key.to_string(), &p)).id(format!("tool-{}", d.name)));
            if i == 0 || i == 4 || i == 8 {
                tools = tools.push(space().width(4));
            }
        }

        let modes = segmented(
            &p,
            [("Model", Mode::Model), ("Sketch", Mode::Sketch), ("Print", Mode::Print)],
            self.mode,
            Message::Mode,
            12,
        );

        let theme_seg = {
            let mut r = Row::new().spacing(0);
            for (c, ic, name) in [
                (ThemeChoice::Auto, icons::auto as fn() -> svg::Handle, "Match System"),
                (ThemeChoice::Light, icons::sun, "Light"),
                (ThemeChoice::Dark, icons::moon, "Dark"),
            ] {
                let on = self.theme_choice == c;
                let b = button(
                    svg(ic())
                        .width(14)
                        .height(14)
                        .style(move |_, _| svg::Style { color: Some(if on { p.text } else { p.text2 }) }),
                )
                .padding([5, 9])
                .on_press(Message::ThemeChoice(c))
                .style(move |_, s| seg_button(&p, s, on));
                r = r.push(tip(b, name, "", &p));
            }
            container(r).padding(2).style(move |_| seg_track(&p))
        };

        let search = button(
            row![
                svg(icons::search()).width(13).height(13).style(move |_, _| svg::Style { color: Some(p.text2) }),
                text("Search").size(13).color(p.text2),
                space().width(Length::Fill),
                text("⌘K").size(12).color(p.text3),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .width(180)
        .padding([6, 10])
        .on_press(Message::TogglePalette)
        .style(move |_, s| {
            let mut st = seg_track(&p);
            if matches!(s, button::Status::Hovered | button::Status::Pressed) {
                st.background = Some(Background::Color(p.hover_strong));
            }
            button::Style {
                background: st.background,
                text_color: p.text,
                border: st.border,
                shadow: Shadow::default(),
                snap: true,
            }
        });

        let title = column![
            text("Bracket").size(13).font(SF_SEMI).color(p.text),
            text("Edited just now").size(11).color(p.text2),
        ]
        .spacing(0);

        let bar = row![
            space().width(78), // traffic lights
            title,
            space().width(Length::Fill),
            tools,
            space().width(14),
            modes,
            space().width(Length::Fill),
            theme_seg,
            space().width(10),
            search,
        ]
        .align_y(Alignment::Center)
        .padding([0, 12])
        .height(TOOLBAR_H);
        container(bar).style(move |_| bg(p.chrome)).into()
    }

    fn sidebar(&self, p: &Pal) -> Element<'_, Message> {
        let p = *p;
        let mut list = Column::new().spacing(1);
        for (i, it) in TREE.iter().enumerate() {
            let sel = self.selected == i;
            let chevron: Element<'_, Message> = match it.expanded {
                Some(e) => svg(if e { icons::chevron_down() } else { icons::chevron_right() })
                    .width(12)
                    .height(12)
                    .style(move |_, _| svg::Style { color: Some(p.text3) })
                    .into(),
                None => space().width(12).into(),
            };
            let r = row![
                space().width(it.depth as f32 * 16.0),
                chevron,
                svg((it.icon)())
                    .width(16)
                    .height(16)
                    .style(move |_, _| svg::Style { color: Some(if sel { p.accent } else { p.icon }) }),
                text(it.name).size(13).color(p.text).font(if sel { SF_MED } else { SF }),
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            list = list.push(
                button(r)
                    .width(Length::Fill)
                    .padding([5, 8])
                    .on_press(Message::Select(i))
                    .style(move |_, s| row_button(&p, s, sel)),
            );
        }
        let body = column![
            row![
                text("HISTORY").size(11).font(SF_SEMI).color(p.text3),
                space().width(Length::Fill),
                text("10").size(11).color(p.text3)
            ]
            .padding([0, 10]),
            list,
            space().height(14),
            container(text("BODIES").size(11).font(SF_SEMI).color(p.text3)).padding([0, 10]),
            row![
                svg(icons::body()).width(16).height(16).style(move |_, _| svg::Style { color: Some(p.icon) }),
                text("Bracket").size(13).color(p.text),
                space().width(Length::Fill),
                text("PLA").size(11).color(p.text2),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .padding([5, 26]),
        ]
        .spacing(6)
        .padding([14, 10]);
        container(scrollable(body).height(Length::Fill))
            .width(SIDEBAR_W)
            .height(Length::Fill)
            .style(move |_| bg(p.sidebar))
            .into()
    }

    fn viewport(&self, p: &Pal) -> Element<'_, Message> {
        let p = *p;
        let cube = shader(cube::CubeView {
            yaw: self.yaw + self.spin,
            pitch: self.pitch,
            bg_top: p.vp_top,
            bg_bottom: p.vp_bottom,
            base: p.part,
            edge: p.part_edge,
            grid: p.grid,
        })
        .width(Length::Fill)
        .height(Length::Fill);
        let chip = |label: String| {
            container(text(label).size(11).font(SF_MED).color(p.text2))
                .padding([4, 9])
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.overlay)),
                    border: Border { radius: Radius::from(7), width: 1.0, color: p.border },
                    shadow: Shadow { color: p.shadow, offset: Vector::new(0.0, 1.0), blur_radius: 6.0 },
                    ..Default::default()
                })
        };
        let tool_name = TOOLS.iter().find(|d| d.tool == self.tool).map(|d| d.name).unwrap_or("");
        let overlay = column![
            row![chip("Perspective".into()), space().width(6), chip(format!("Tool: {tool_name}"))],
            space().height(Length::Fill),
            row![
                chip("Drag to orbit".into()),
                space().width(Length::Fill),
                chip(if self.paused { "Paused".into() } else { "Spinning".into() })
            ],
        ]
        .padding(12);
        container(stack![cube, overlay]).id("viewport").width(Length::Fill).height(Length::Fill).into()
    }

    fn inspector(&self, p: &Pal) -> Element<'_, Message> {
        let p = *p;
        let section = |t: &'static str| text(t).size(11).font(SF_SEMI).color(p.text3);
        let mut fields = Column::new().spacing(8);
        for (i, name) in FIELDS.iter().enumerate() {
            let scrubbable = i == 0;
            let label = text(*name).size(13).color(p.text2);
            let label: Element<'_, Message> = if scrubbable {
                let active = self.scrub == Some(i);
                container(scrub::scrub(
                    container(
                        row![
                            text(*name).size(13).color(if active { p.accent } else { p.text2 }),
                            text("↔").size(11).color(p.text3)
                        ]
                        .spacing(4),
                    )
                    .padding([2, 0]),
                    move |dx| Message::Scrub(i, dx),
                    Message::ScrubStart(i),
                    Message::ScrubEnd,
                ))
                .id(format!("scrub-{i}"))
                .into()
            } else {
                label.into()
            };
            let input = text_input("0.00", &self.fields[i].edit)
                .on_input(move |s| Message::FieldInput(i, s))
                .on_submit(Message::FieldSubmit(i))
                .size(13)
                .padding([5, 8])
                .align_x(iced::alignment::Horizontal::Right)
                .style(move |_, s| field_style(&p, s));
            let unit = text("mm").size(12).color(p.text3);
            fields = fields.push(
                row![
                    container(label).width(Length::FillPortion(5)),
                    container(input).width(Length::FillPortion(5)),
                    container(unit).width(24)
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        let stat = |k: &'static str, v: String| {
            row![text(k).size(13).color(p.text2), space().width(Length::Fill), text(v).size(13).color(p.text)]
        };
        let f = &self.fields;
        let vol = f[0].value * f[1].value * f[2].value / 1000.0;
        let card = |content: Element<'static, Message>| {
            container(content).padding(12).width(Length::Fill).style(move |_| container::Style {
                background: Some(Background::Color(p.card)),
                border: Border { radius: Radius::from(10), width: 1.0, color: p.border },
                ..Default::default()
            })
        };
        let selected_name = TREE[self.selected].name;
        let body = column![
            row![
                svg((TREE[self.selected].icon)()).width(18).height(18).style(move |_, _| svg::Style { color: Some(p.accent) }),
                text(selected_name).size(15).font(SF_SEMI).color(p.text),
                space().width(Length::Fill),
                text("Feature").size(11).color(p.text3),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            section("DIMENSIONS"),
            card(fields.into()),
            section("PROPERTIES"),
            card(
                column![
                    stat("Volume", format!("{vol:.2} cm³")),
                    stat("Weight (PLA)", format!("{:.1} g", vol * 1.24)),
                    stat("Bounding box", format!("{:.0} × {:.0} × {:.0} mm", f[0].value, f[1].value, f[2].value)),
                ]
                .spacing(8)
                .into()
            ),
            section("PRINTABILITY"),
            card(
                row![
                    svg(icons::check()).width(16).height(16).style(move |_, _| svg::Style {
                        color: Some(Color::from_rgb8(0x34, 0xC7, 0x59))
                    }),
                    text("Fits build plate · no overhangs").size(13).color(p.text)
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
            ),
        ]
        .spacing(10)
        .padding([16, 14]);
        container(scrollable(body).height(Length::Fill))
            .width(INSPECTOR_W)
            .height(Length::Fill)
            .style(move |_| bg(p.sidebar))
            .into()
    }

    fn status_bar(&self, p: &Pal) -> Element<'_, Message> {
        let p = *p;
        container(
            row![
                text("Ready").size(11).color(p.text2),
                space().width(Length::Fill),
                text("Units: mm  ·  PLA  ·  Grid 5 mm").size(11).color(p.text2),
            ]
            .padding([0, 12])
            .align_y(Alignment::Center)
            .height(STATUS_H),
        )
        .style(move |_| bg(p.chrome))
        .into()
    }

    fn palette(&self, p: &Pal) -> Element<'_, Message> {
        let p = *p;
        let q = self.query.to_lowercase();
        let mut list = Column::new().spacing(2);
        let mut first = true;
        for (i, (name, key)) in COMMANDS.iter().enumerate() {
            if !q.is_empty() && !name.to_lowercase().contains(&q) {
                continue;
            }
            let hi = first;
            first = false;
            list = list.push(
                button(
                    row![
                        text(*name).size(13).color(if hi { Color::WHITE } else { p.text }),
                        space().width(Length::Fill),
                        text(*key).size(12).color(if hi { Color { a: 0.8, ..Color::WHITE } } else { p.text3 }),
                    ]
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([7, 10])
                .on_press(Message::RunCommand(i))
                .style(move |_, s| {
                    let bgc = if hi {
                        Some(Background::Color(p.accent))
                    } else if matches!(s, button::Status::Hovered) {
                        Some(Background::Color(p.hover))
                    } else {
                        None
                    };
                    button::Style {
                        background: bgc,
                        text_color: p.text,
                        border: Border { radius: Radius::from(7), ..Default::default() },
                        ..Default::default()
                    }
                }),
            );
        }
        let first_match = COMMANDS
            .iter()
            .position(|(n, _)| q.is_empty() || n.to_lowercase().contains(&q))
            .map(Message::RunCommand)
            .unwrap_or(Message::ClosePalette);
        let card = container(
            column![
                row![
                    svg(icons::search()).width(16).height(16).style(move |_, _| svg::Style { color: Some(p.text2) }),
                    text_input("Search commands…", &self.query)
                        .id("palette-input")
                        .on_input(Message::Query)
                        .on_submit(first_match)
                        .size(16)
                        .padding([4, 0])
                        .style(move |_, _| text_input::Style {
                            background: Background::Color(Color::TRANSPARENT),
                            border: Border::default(),
                            icon: p.text2,
                            placeholder: p.text3,
                            value: p.text,
                            selection: Color { a: 0.3, ..p.accent },
                        }),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .padding([6, 6]),
                rule::horizontal(1).style(move |_| hairline(p.border)),
                list,
            ]
            .spacing(8),
        )
        .width(560)
        .padding(10)
        .style(move |_| container::Style {
            background: Some(Background::Color(p.popover)),
            border: Border { radius: Radius::from(14), width: 1.0, color: p.border_strong },
            shadow: Shadow { color: Color { a: 0.28, ..Color::BLACK }, offset: Vector::new(0.0, 12.0), blur_radius: 40.0 },
            ..Default::default()
        });
        let scrim = mouse_area(
            container(column![space().height(150), card].width(Length::Fill).align_x(Alignment::Center))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| bg(Color { a: if self.dark() { 0.35 } else { 0.15 }, ..Color::BLACK })),
        )
        .on_press(Message::ClosePalette);
        opaque(scrim)
    }
}

fn fail(why: &str) -> ! {
    println!("SELFTEST FAIL: {why}");
    metrics::summary();
    std::process::exit(1);
}

fn find_task(name: &'static str) -> Task<Message> {
    use iced::widget::selector::{find, id};
    find(id(name)).map(move |r| Message::SelfTestProbe(name, r.map(|t| t.bounds())))
}

/// Global keyboard routing. ⌘K and Escape work even while a text field is focused;
/// single-letter tool shortcuts only fire when no widget consumed the key.
fn on_event(e: Event, status: event::Status, _w: window::Id) -> Option<Message> {
    static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *TRACE.get_or_init(|| env("TRACE_EVENTS").is_some()) && !matches!(e, Event::Window(_)) {
        eprintln!("event {e:?} {status:?}");
    }
    let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = e else { return None };
    match key.as_ref() {
        Key::Character("k") if modifiers.command() => Some(Message::TogglePalette),
        Key::Named(Named::Escape) => Some(Message::ClosePalette),
        Key::Character(c) if status == event::Status::Ignored && modifiers.is_empty() => {
            let ch = c.chars().next()?.to_ascii_uppercase();
            TOOLS.iter().find(|d| d.key == ch).map(|d| Message::Tool(d.tool))
        }
        _ => None,
    }
}

// ------------------------------------------------------------------ design tokens

#[derive(Clone, Copy)]
struct Pal {
    content: Color,
    chrome: Color,
    sidebar: Color,
    card: Color,
    popover: Color,
    overlay: Color,
    border: Color,
    border_strong: Color,
    text: Color,
    text2: Color,
    text3: Color,
    icon: Color,
    accent: Color,
    hover: Color,
    hover_strong: Color,
    selected: Color,
    track: Color,
    thumb: Color,
    field: Color,
    shadow: Color,
    vp_top: Color,
    vp_bottom: Color,
    part: Color,
    part_edge: Color,
    grid: Color,
}

fn rgb(h: u32) -> Color {
    Color::from_rgb8((h >> 16) as u8, (h >> 8) as u8, h as u8)
}
fn rgba(h: u32, a: f32) -> Color {
    Color { a, ..rgb(h) }
}

impl Pal {
    fn light() -> Self {
        Pal {
            content: rgb(0xFFFFFF),
            chrome: rgb(0xF6F6F7),
            sidebar: rgb(0xF4F4F6),
            card: rgb(0xFFFFFF),
            popover: rgb(0xFCFCFD),
            overlay: rgba(0xFFFFFF, 0.85),
            border: rgba(0x000000, 0.08),
            border_strong: rgba(0x000000, 0.12),
            text: rgb(0x1D1D1F),
            text2: rgb(0x6E6E73),
            text3: rgb(0xA1A1A6),
            icon: rgb(0x4A4A4F),
            accent: rgb(0x007AFF),
            hover: rgba(0x000000, 0.05),
            hover_strong: rgba(0x000000, 0.08),
            selected: rgba(0x007AFF, 0.12),
            track: rgba(0x767680, 0.12),
            thumb: rgb(0xFFFFFF),
            field: rgb(0xFFFFFF),
            shadow: rgba(0x000000, 0.10),
            vp_top: rgb(0xF7F8FA),
            vp_bottom: rgb(0xE4E7EC),
            part: rgb(0xB9C6D8),
            part_edge: rgb(0x3B4452),
            grid: rgba(0x6B7280, 0.6),
        }
    }
    fn dark() -> Self {
        Pal {
            content: rgb(0x1E1E20),
            chrome: rgb(0x2A2A2D),
            sidebar: rgb(0x252527),
            card: rgb(0x2E2E31),
            popover: rgb(0x2C2C2F),
            overlay: rgba(0x2C2C2F, 0.85),
            border: rgba(0xFFFFFF, 0.08),
            border_strong: rgba(0xFFFFFF, 0.14),
            text: rgb(0xF5F5F7),
            text2: rgb(0x98989D),
            text3: rgb(0x6C6C70),
            icon: rgb(0xC7C7CC),
            accent: rgb(0x0A84FF),
            hover: rgba(0xFFFFFF, 0.06),
            hover_strong: rgba(0xFFFFFF, 0.10),
            selected: rgba(0x0A84FF, 0.22),
            track: rgba(0x767680, 0.24),
            thumb: rgb(0x636366),
            field: rgba(0xFFFFFF, 0.05),
            shadow: rgba(0x000000, 0.35),
            vp_top: rgb(0x2C2E33),
            vp_bottom: rgb(0x17181B),
            part: rgb(0x8DA2BE),
            part_edge: rgb(0x0C0E12),
            grid: rgba(0xFFFFFF, 0.28),
        }
    }
}

fn bg(c: Color) -> container::Style {
    container::Style { background: Some(Background::Color(c)), ..Default::default() }
}

fn hairline(c: Color) -> rule::Style {
    rule::Style { color: c, radius: Radius::default(), fill_mode: rule::FillMode::Full, snap: true }
}

fn icon_button(p: &Pal, s: button::Status, active: bool) -> button::Style {
    let background = if active {
        Some(Background::Color(p.selected))
    } else {
        match s {
            button::Status::Hovered => Some(Background::Color(p.hover)),
            button::Status::Pressed => Some(Background::Color(p.hover_strong)),
            _ => None,
        }
    };
    button::Style {
        background,
        text_color: p.text,
        border: Border { radius: Radius::from(7), ..Default::default() },
        shadow: Shadow::default(),
        snap: true,
    }
}

fn row_button(p: &Pal, s: button::Status, sel: bool) -> button::Style {
    let background = if sel {
        Some(Background::Color(p.selected))
    } else if matches!(s, button::Status::Hovered) {
        Some(Background::Color(p.hover))
    } else {
        None
    };
    button::Style {
        background,
        text_color: p.text,
        border: Border { radius: Radius::from(6), ..Default::default() },
        shadow: Shadow::default(),
        snap: true,
    }
}

fn seg_track(p: &Pal) -> container::Style {
    container::Style {
        background: Some(Background::Color(p.track)),
        border: Border { radius: Radius::from(8), ..Default::default() },
        ..Default::default()
    }
}

fn seg_button(p: &Pal, s: button::Status, on: bool) -> button::Style {
    button::Style {
        background: if on {
            Some(Background::Color(p.thumb))
        } else if matches!(s, button::Status::Hovered) {
            Some(Background::Color(p.hover))
        } else {
            None
        },
        text_color: if on { p.text } else { p.text2 },
        border: Border { radius: Radius::from(6), width: if on { 0.5 } else { 0.0 }, color: p.border },
        shadow: if on {
            Shadow { color: p.shadow, offset: Vector::new(0.0, 1.0), blur_radius: 3.0 }
        } else {
            Shadow::default()
        },
        snap: true,
    }
}

fn segmented<'a, T: Copy + PartialEq + 'a>(
    p: &Pal,
    items: [(&'static str, T); 3],
    current: T,
    msg: fn(T) -> Message,
    size: u16,
) -> Element<'a, Message> {
    let p = *p;
    let mut r = Row::new().spacing(0);
    for (label, v) in items {
        let on = v == current;
        r = r.push(
            button(text(label).size(size as f32).font(if on { SF_MED } else { SF }))
                .padding([4, 14])
                .on_press(msg(v))
                .style(move |_, s| seg_button(&p, s, on)),
        );
    }
    container(r).padding(2).style(move |_| seg_track(&p)).into()
}

fn field_style(p: &Pal, s: text_input::Status) -> text_input::Style {
    let focused = matches!(s, text_input::Status::Focused { .. });
    text_input::Style {
        background: Background::Color(p.field),
        border: Border {
            radius: Radius::from(6),
            width: if focused { 2.0 } else { 1.0 },
            color: if focused { Color { a: 0.7, ..p.accent } } else { p.border_strong },
        },
        icon: p.text2,
        placeholder: p.text3,
        value: p.text,
        selection: Color { a: 0.3, ..p.accent },
    }
}

fn tip<'a>(content: impl Into<Element<'a, Message>>, name: &'a str, key: &str, p: &Pal) -> Element<'a, Message> {
    let p = *p;
    let label: Element<'a, Message> = if key.is_empty() {
        text(name).size(12).color(p.text).into()
    } else {
        row![text(name).size(12).color(p.text), text(key.to_string()).size(12).color(p.text3)]
            .spacing(8)
            .into()
    };
    tooltip(
        content,
        container(label).padding([4, 8]).style(move |_| container::Style {
            background: Some(Background::Color(p.popover)),
            border: Border { radius: Radius::from(6), width: 1.0, color: p.border_strong },
            shadow: Shadow { color: p.shadow, offset: Vector::new(0.0, 2.0), blur_radius: 8.0 },
            ..Default::default()
        }),
        tooltip::Position::Bottom,
    )
    .gap(6)
    .into()
}
