mod app;
mod os;
mod rendering;
mod ui;

pub fn run() {
    os::console::attach_for_cli();
    app::cli::main();
}
