#![no_std]
#![no_main]
const VIEW: &[quartz_ui::Node<'static>] = &[];
mod monitor;
use monitor::run;
quartz::entry!(run);
