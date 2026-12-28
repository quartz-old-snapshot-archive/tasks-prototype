//! Live observations and confirmed requests to seed.
use core::fmt::Write;
use quartz::{App, Result, Screen, Task, Terminal, status};

pub fn run(app: App) -> Result<i32> {
    let mut term = app.terminal()?;
    term.write(b"\x1b[?1049h\x1b[?25l")?;
    if gui() {
        term.write(quartz_ui::MANAGER)?;
    }
    let result = monitor(&app, &mut term);
    term.write(b"\x1b[?25h\x1b[?1049l\n")?;
    result
}

fn gui() -> bool {
    !crate::VIEW.is_empty()
}
fn label(task: &Task) -> &str {
    core::str::from_utf8(task.name.split(|b| *b == 0).next().unwrap()).unwrap_or("?")
}

fn monitor(app: &App, term: &mut Terminal) -> Result<i32> {
    let mut frame = Screen::new();
    let mut rows: [Option<Task>; 16] = core::array::from_fn(|_| None);
    let mut percent = [None; 16];
    let resume = app.document()?.resume;
    let mut resources = resume & 0x8000 != 0;
    let mut selected = usize::from((resume & 0x7fff) >> 1);
    let mut first = 0;
    let mut frozen = false;
    let mut confirm = false;
    let mut message = "";
    let mut last = 0;
    let mut count = 0;
    let mut redraw = true;
    loop {
        let now = app.now()?;
        if !frozen && !confirm && (last == 0 || now - last >= 1_000_000_000) {
            count = 0;
            for i in 0..rows.len() {
                let Some(task) = app.task(i as u32)? else {
                    break;
                };
                if task.state == 0 {
                    continue;
                }
                percent[count] = rows[count]
                    .as_ref()
                    .filter(|old| old.instance == task.instance)
                    .map(|old| {
                        let ticks = task.cpu_ticks.wrapping_sub(old.cpu_ticks);
                        (u64::from(ticks) * 1_000_000_000 / (now - last).max(1)).min(100)
                    });
                rows[count] = Some(task);
                count += 1;
            }
            if count == 0 {
                return Err(status::UNSUPPORTED);
            }
            selected = selected.min(count - 1);
            if last == 0 {
                frozen = resume & 1 != 0;
            }
            last = now;
            redraw = true;
        }
        let current = rows[selected].as_ref().unwrap();
        if redraw {
            use quartz_ui::Node;
            let cli = &[
                Node::Slot("columns"),
                Node::Slot("processes"),
                Node::Slot("memory"),
                Node::Slot("help"),
            ];
            for node in if gui() { crate::VIEW } else { cli } {
                match *node {
                    Node::Slot("tabs") => {
                        use quartz_ui::Widget;
                        quartz_ui::widget(
                            &mut frame,
                            if resources {
                                Widget::TabB
                            } else {
                                Widget::TabA
                            },
                        )
                        .map_err(|_| status::IO_ERROR)?;
                        writeln!(frame, "Processes|Resources").map_err(|_| status::IO_ERROR)?;
                    }
                    Node::Slot("resources") => {
                        if !resources {
                            continue;
                        }
                        let total: u32 =
                            rows[..count].iter().flatten().map(|t| t.private_kib).sum();
                        let cpu = percent[..count].iter().flatten().sum::<u64>().min(100);
                        let mut meter = |value: u64, args: core::fmt::Arguments| -> Result<()> {
                            quartz_ui::widget(&mut frame, quartz_ui::Widget::Meter)
                                .map_err(|_| status::IO_ERROR)?;
                            writeln!(frame, "{value}|{args}").map_err(|_| status::IO_ERROR)
                        };
                        if percent[..count].iter().any(Option::is_some) {
                            meter(cpu, format_args!("CPU    {cpu}% across {count} processes"))?;
                        } else {
                            meter(0, format_args!("CPU    Sampling..."))?;
                        }
                        let mut totals = [0u64; 4];
                        for task in rows[..count].iter().flatten() {
                            if let Some(parts) = task.memory_kib {
                                for (sum, v) in totals.iter_mut().zip(parts) {
                                    *sum += u64::from(v);
                                }
                            }
                        }
                        for (name, kib) in ["Images", "Stacks", "Page tables", "Anonymous"]
                            .into_iter()
                            .zip(totals)
                        {
                            meter(
                                100 * kib / u64::from(total.max(1)),
                                format_args!("{name}    {kib} KiB"),
                            )?;
                        }
                        quartz_ui::widget(&mut frame, quartz_ui::Widget::Detail)
                            .map_err(|_| status::IO_ERROR)?;
                        writeln!(frame, "Private memory    {total} KiB across all processes")
                            .map_err(|_| status::IO_ERROR)?;
                    }
                    Node::Slot(_) if resources => continue,
                    Node::Slot("columns") => {
                        if gui() {
                            quartz_ui::widget(&mut frame, quartz_ui::Widget::Columns)
                                .map_err(|_| status::IO_ERROR)?;
                        }
                        writeln!(
                            frame,
                            " {:13}State        CPU%  Private KiB  Dispatches",
                            if gui() { "Process" } else { "Tasks" }
                        )
                        .map_err(|_| status::IO_ERROR)?;
                    }
                    Node::Slot("processes") => {
                        first = frame.row();
                        for (i, row) in rows[..count].iter().enumerate() {
                            let task = row.as_ref().unwrap();
                            let state = match task.state {
                                1 => "running",
                                2 => "ready",
                                3 => "sleeping",
                                _ => "waiting",
                            };
                            if gui() {
                                quartz_ui::widget(
                                    &mut frame,
                                    if selected == i {
                                        quartz_ui::Widget::Current
                                    } else {
                                        quartz_ui::Widget::Table
                                    },
                                )
                                .map_err(|_| status::IO_ERROR)?;
                            }
                            let mark = if i == selected && !gui() { '>' } else { ' ' };
                            write!(frame, "{mark}{:12.12} {state:11}", label(task))
                                .map_err(|_| status::IO_ERROR)?;
                            match percent[i] {
                                Some(p) => write!(frame, "{p:5}"),
                                None => write!(frame, "    -"),
                            }
                            .map_err(|_| status::IO_ERROR)?;
                            writeln!(frame, "{:13}{:12}", task.private_kib, task.dispatches)
                                .map_err(|_| status::IO_ERROR)?;
                        }
                    }
                    Node::Slot("memory") if gui() => {
                        quartz_ui::widget(&mut frame, quartz_ui::Widget::Detail)
                            .map_err(|_| status::IO_ERROR)?;
                        writeln!(
                            frame,
                            "{}     CPU {} ms     {} KiB private     {}",
                            label(current),
                            u64::from(current.cpu_ticks) * 10,
                            current.private_kib,
                            if current.can_end {
                                "Supervised"
                            } else {
                                "Protected"
                            }
                        )
                        .map_err(|_| status::IO_ERROR)?;
                        if let Some([a, b, c, d]) = current.memory_kib {
                            quartz_ui::widget(&mut frame, quartz_ui::Widget::Detail)
                                .map_err(|_| status::IO_ERROR)?;
                            writeln!(
                                frame,
                                "Image {a}    Stack {b}    Tables {c}    Anonymous {d}   KiB"
                            )
                            .map_err(|_| status::IO_ERROR)?;
                        }
                    }
                    Node::Slot("memory") => {
                        writeln!(
                            frame,
                            "\nSelected   {}   CPU {} ms   {}",
                            label(current),
                            u64::from(current.cpu_ticks) * 10,
                            if current.can_end {
                                "supervised"
                            } else {
                                "protected"
                            }
                        )
                        .map_err(|_| status::IO_ERROR)?;
                        if let Some([image, stack, tables, anon]) = current.memory_kib {
                            writeln!(frame,"Private KiB   image {image}   stack {stack}   page tables {tables}   anonymous {anon}").map_err(|_|status::IO_ERROR)?;
                        }
                        let total: u32 =
                            rows[..count].iter().flatten().map(|t| t.private_kib).sum();
                        writeln!(
                frame,
                "Total private   {total} KiB   (excludes kernel stacks and shared pages)\n"
            )
            .map_err(|_| status::IO_ERROR)?;
                    }
                    Node::Actions {
                        hint,
                        cancel,
                        accept,
                    } => {
                        if confirm {
                            quartz_ui::actions(
                                &mut frame,
                                "End selected process? Seed will restart it.",
                                "Cancel",
                                "End",
                            )
                        } else {
                            quartz_ui::actions(
                                &mut frame,
                                if message.is_empty() { hint } else { message },
                                if resources || !current.can_end || frozen {
                                    "Close"
                                } else {
                                    cancel
                                },
                                if frozen { "Resume" } else { accept },
                            )
                        }
                        .map_err(|_| status::IO_ERROR)?;
                    }
                    Node::Slot("help") => {
                        if confirm {
                            writeln!(frame, "End {}? Seed will restart it. [y/N]", label(current))
                        } else {
                            writeln!(
                                frame,
                                "j/k select   x end   space freeze   q quit\n{}",
                                if frozen {
                                    "Frozen   space resume"
                                } else {
                                    message
                                }
                            )
                        }
                        .map_err(|_| status::IO_ERROR)?;
                    }
                    _ => return Err(status::INVALID_ARGUMENT),
                }
            }
            frame.present(term)?;
            redraw = false;
        }
        let Some(key) = app.try_key()? else {
            app.sleep_until(now + 50_000_000)?;
            continue;
        };
        let key = match key {
            quartz_ui::SUSPEND if gui() => {
                return Ok(quartz_ui::suspend(
                    (resources as u16) << 15 | (selected as u16) << 1 | frozen as u16,
                ));
            }
            quartz_ui::ACCEPT if gui() && confirm => b'y',
            quartz_ui::CANCEL if gui() && confirm => b'n',
            quartz_ui::ACCEPT if gui() => b' ',
            quartz_ui::CANCEL if gui() => {
                if resources || !current.can_end || frozen {
                    b'q'
                } else {
                    b'x'
                }
            }
            27 if gui() => {
                if app.try_key()? != Some(b'[') {
                    continue;
                }
                match term.key()? {
                    b'A' => b'k',
                    b'B' => b'j',
                    _ => continue,
                }
            }
            150 if gui() => {
                let side = term.key()?;
                if !confirm {
                    resources = side == 178;
                }
                redraw = true;
                continue;
            }
            _ => key,
        };
        if matches!(key, b'q' | 3 | 27) {
            return Ok(0);
        }
        redraw = true;
        message = "";
        if confirm {
            confirm = false;
            message = if matches!(key, b'y' | b'Y') {
                if app.end_task(current.instance).is_ok() {
                    "Termination requested"
                } else {
                    "Process changed or denied"
                }
            } else {
                "Cancelled"
            };
            continue;
        }
        if gui() && key == 9 {
            resources = !resources;
            continue;
        }
        if resources && key != b' ' {
            continue;
        }
        if gui()
            && let Some(row) = quartz_ui::clicked(key)
            && (first..first + count).contains(&row)
        {
            selected = row - first;
        }
        match key {
            b' ' => frozen = !frozen,
            b'j' => selected = (selected + 1) % count,
            b'k' => selected = (selected + count - 1) % count,
            b'x' if !frozen && current.can_end => confirm = true,
            b'x' if frozen => message = "Resume to end a process",
            b'x' => message = "Protected process",
            _ => {}
        }
    }
}
