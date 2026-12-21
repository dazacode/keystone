//! The TUI: mod list with state, the selected mod's problems and log, and keys
//! for play, on/off, fix and doctor. Everything here calls the same functions
//! as the CLI.

use crate::state::{self, State};
use crate::{doctor, play, Ctx};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

struct App {
    c: Ctx,
    plan: state::Plan,
    sel: ListState,
    message: String,
    show_doctor: bool,
}

impl App {
    fn reload(&mut self) {
        let st = state::read_status(&self.c.paths);
        self.plan = state::check(&self.c.paths, self.c.build.as_deref().ok(), &st);
        if self.sel.selected().is_none_or(|i| i >= self.plan.mods.len()) {
            self.sel.select(if self.plan.mods.is_empty() { None } else { Some(0) });
        }
    }
    fn selected(&self) -> Option<&state::Verdict> {
        self.sel.selected().and_then(|i| self.plan.mods.get(i))
    }
}

fn color(s: &State) -> Color {
    match s {
        State::Ok => Color::Green,
        State::Broken => Color::Red,
        State::SetAside => Color::Yellow,
        State::Disabled => Color::DarkGray,
    }
}

pub fn run(c: Ctx) -> Result<(), String> {
    let st = state::read_status(&c.paths);
    let plan = state::check(&c.paths, c.build.as_deref().ok(), &st);
    let mut app = App { c, plan, sel: ListState::default(), message: String::new(), show_doctor: false };
    app.reload();
    let mut term = ratatui::init();
    let result = event_loop(&mut term, &mut app);
    ratatui::restore();
    result
}

fn event_loop(term: &mut ratatui::DefaultTerminal, app: &mut App) -> Result<(), String> {
    loop {
        term.draw(|f| draw(f, app)).map_err(|e| e.to_string())?;
        let Event::Key(k) = event::read().map_err(|e| e.to_string())? else { continue };
        if k.kind != KeyEventKind::Press {
            continue;
        }
        let n = app.plan.mods.len();
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
            KeyCode::Down | KeyCode::Char('j') if n > 0 => app.sel.select(Some((app.sel.selected().unwrap_or(0) + 1) % n)),
            KeyCode::Up | KeyCode::Char('k') if n > 0 => app.sel.select(Some((app.sel.selected().unwrap_or(0) + n - 1) % n)),
            KeyCode::Char('r') => {
                app.reload();
                app.message = "Checked again.".into();
            }
            KeyCode::Char('d') => app.show_doctor = !app.show_doctor,
            KeyCode::Char(' ') => {
                if let Some(v) = app.selected().cloned() {
                    let enable = v.state == State::Disabled;
                    app.message = match play::move_mod(&app.c.paths, &v.id, enable) {
                        Ok(()) => format!("{} is {}.", v.id, if enable { "on" } else { "off" }),
                        Err(e) => e,
                    };
                    app.reload();
                }
            }
            KeyCode::Char('f') => {
                if let Some(v) = app.selected().cloned() {
                    let mut st = state::read_status(&app.c.paths);
                    let mut fresh = st.clone();
                    fresh.mods.remove(&v.id);
                    let plan = state::check(&app.c.paths, app.c.build.as_deref().ok(), &fresh);
                    let now = plan.mods.iter().find(|x| x.id == v.id).cloned();
                    app.message = match now {
                        Some(x) if x.state == State::Ok => {
                            st.mods.remove(&v.id);
                            let _ = state::write_status(&app.c.paths, &mut st);
                            state::log_line(&app.c.paths, &v.id, "INFO", "fix", "checks pass: cleared, it loads at the next start");
                            format!("{}: checks pass, it loads at the next start.", v.id)
                        }
                        Some(x) => format!("{} still has problems: {}", v.id, x.problems.join("; ")),
                        None => "Mod not found.".into(),
                    };
                    app.reload();
                }
            }
            KeyCode::Char('p') | KeyCode::Char('c') => {
                let clean = k.code == KeyCode::Char('c');
                let Some(port) = app.c.cfg.port.clone() else {
                    app.message = "No port set: quit and run `keystone setup`".into();
                    continue;
                };
                ratatui::restore();
                println!("Starting {}{}... close the game to come back.", port.kind, if clean { " without mods" } else { "" });
                let r = play::run(&app.c.cfg, &app.c.paths, &port, &app.plan, clean);
                *term = ratatui::init();
                app.message = match r {
                    Ok(o) if o.loader_ran == Some(false) => "The port closed without loading Keystone's loader: no mods ran. Press d for the doctor.".into(),
                    Ok(o) => match &o.blamed {
                        Some((id, why)) => format!("The game closed. Crash caused by {id}: {why}. Set aside."),
                        None if o.set_aside.is_empty() => format!("The game closed. {} mod(s) ran, none set aside.", o.planned.len()),
                        None => format!("The game closed. Set aside: {}", o.set_aside.join(", ")),
                    },
                    Err(e) => e,
                };
                app.reload();
            }
            _ => {}
        }
    }
}

fn draw(f: &mut ratatui::Frame, app: &mut App) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(5), Constraint::Length(1), Constraint::Length(1)])
        .split(f.area());
    let build = app.c.build.clone().unwrap_or_else(|e| e);
    let port = app.c.cfg.port.as_ref().map(|p| p.kind.clone()).unwrap_or_else(|| "no port".into());
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" KEYSTONE ", Style::default().add_modifier(Modifier::BOLD | Modifier::REVERSED)),
            Span::raw(format!("  {}  |  {build}  |  {port}", app.c.paths.game.display())),
        ])),
        rows[0],
    );

    let cols = Layout::default().direction(Direction::Horizontal).constraints([Constraint::Percentage(38), Constraint::Percentage(62)]).split(rows[1]);
    let items: Vec<ListItem> = app
        .plan
        .mods
        .iter()
        .map(|v| {
            ListItem::new(Line::from(vec![
                Span::styled(format!("{:<10}", v.state.word()), Style::default().fg(color(&v.state))),
                Span::raw(v.id.clone()),
            ]))
        })
        .collect();
    let title = format!(" Mods ({}) ", app.plan.mods.len());
    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title(title))
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED))
        .highlight_symbol("> ");
    f.render_stateful_widget(list, cols[0], &mut app.sel);

    let mut lines: Vec<Line> = Vec::new();
    let title;
    if app.show_doctor {
        title = " Doctor ".to_string();
        let d = doctor(&app.c);
        if d.is_empty() {
            lines.push(Line::from("Nothing wrong found."));
        }
        for x in d {
            let c = match x.level {
                "error" => Color::Red,
                "warn" => Color::Yellow,
                _ => Color::Gray,
            };
            lines.push(Line::from(Span::styled(format!("[{}] {}", x.level, x.what), Style::default().fg(c))));
            lines.push(Line::from(format!("    -> {}", x.fix)));
        }
    } else if let Some(v) = app.selected() {
        title = format!(" {} ", v.id);
        lines.push(Line::from(Span::styled(v.state.word(), Style::default().fg(color(&v.state)).add_modifier(Modifier::BOLD))));
        for p in &v.problems {
            lines.push(Line::from(format!("- {p}")));
        }
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("Log", Style::default().add_modifier(Modifier::BOLD))));
        let log = state::tail(&app.c.paths.mod_log(&v.id), 30);
        if log.is_empty() {
            lines.push(Line::from("(nothing yet)"));
        }
        for l in log {
            let c = if l.contains(" ERROR ") { Color::Red } else if l.contains(" WARN ") { Color::Yellow } else { Color::Gray };
            lines.push(Line::from(Span::styled(l, Style::default().fg(c))));
        }
    } else {
        title = " Keystone ".to_string();
        lines.push(Line::from(format!("No mods yet. Put each mod in its own folder in {}", app.c.paths.mods.display())));
        lines.push(Line::from("with a mod.json (see docs/spec/mod-json.md)."));
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }).block(Block::default().borders(Borders::ALL).title(title)), cols[1]);

    f.render_widget(Paragraph::new(app.message.clone()).style(Style::default().fg(Color::Cyan)), rows[2]);
    f.render_widget(
        Paragraph::new(" p play   c play clean   space on/off   f fix   d doctor   r check again   q quit").style(Style::default().add_modifier(Modifier::DIM)),
        rows[3],
    );
}
